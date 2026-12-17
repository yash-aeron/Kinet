//! Download queue: spawns `yt-dlp` processes, enforces the concurrency limit
//! and exposes pause / resume / cancel / retry.
//!
//! A single background thread owns the queue state and runs a lightweight
//! current-thread Tokio runtime for the child processes. The UI talks to it
//! through an unbounded command channel and reads immutable [`JobView`]
//! snapshots. A `wake` callback (provided by the app) is invoked whenever the
//! state changes so the UI knows to repaint.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncBufReadExt as _, AsyncRead, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::{select, spawn};

use crate::paths;
use crate::process::KillOnCloseJob;
use crate::ytdlp::{self, FILE_PREFIX, JobSpec, PROGRESS_PREFIX};

pub type JobId = u64;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// ------------------------------------------------------------------ types ---

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobStatus {
    Queued,
    Running,
    Pausing,
    Paused,
    Canceling,
    Canceled,
    Done,
    Failed,
}

impl JobStatus {
    /// Process is alive (or about to be signalled).
    pub fn is_active(self) -> bool {
        matches!(self, Self::Running | Self::Pausing | Self::Canceling)
    }

    /// Still occupying a place in the queue (counts toward the sidebar badge).
    pub fn is_pending(self) -> bool {
        matches!(
            self,
            Self::Queued | Self::Running | Self::Pausing | Self::Paused | Self::Canceling
        )
    }

    pub fn is_finished(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Canceled)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Queued => "QUEUED",
            Self::Running => "DOWNLOADING",
            Self::Pausing => "PAUSING",
            Self::Paused => "PAUSED",
            Self::Canceling => "CANCELING",
            Self::Canceled => "CANCELED",
            Self::Done => "DONE",
            Self::Failed => "FAILED",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobStage {
    Preparing,
    Downloading,
    Processing,
}

/// Immutable snapshot of one queue entry, safe to clone into the UI.
#[derive(Clone, Debug)]
pub struct JobView {
    pub id: JobId,
    pub spec: JobSpec,
    pub status: JobStatus,
    pub stage: JobStage,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub speed: Option<f64>,
    pub eta: Option<u64>,
    pub output_path: Option<PathBuf>,
    pub error: Option<String>,
}

impl JobView {
    pub fn fraction(&self) -> f32 {
        match self.total {
            Some(total) if total > 0 => (self.downloaded as f32 / total as f32).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }

    pub fn display_title(&self) -> &str {
        if self.spec.title.trim().is_empty() {
            self.spec.url.as_str()
        } else {
            self.spec.title.as_str()
        }
    }
}

// --------------------------------------------------------------- commands ---

/// One in-flight download started by the manager.
struct Slot {
    view: JobView,
    ctl: Option<UnboundedSender<JobAction>>,
    /// Per-job scratch folder passed to yt-dlp as its `temp` path. Every
    /// intermediate file (`.part`, fragments, thumbnails, streams being
    /// muxed) lives here, so canceling is a single `remove_dir_all` that
    /// cannot touch finished downloads.
    temp_dir: PathBuf,
    /// Number of launch attempts; > 0 means the next launch resumes.
    attempts: u32,
}

enum QueueCommand {
    Enqueue(Vec<JobSpec>),
    Pause(JobId),
    Resume(JobId),
    Cancel(JobId),
    Retry(JobId),
    Remove(JobId),
    ClearFinished,
    SetConcurrency(usize),
    Shutdown,
}

enum JobAction {
    Pause,
    Cancel,
}

enum JobEvent {
    Line(JobId, String),
    Exited(JobId, Option<i32>),
    Paused(JobId),
    Canceled(JobId),
}

/// Handle to the queue manager. Cheap to keep in app state; dropping it shuts
/// the manager down.
pub struct DownloadManager {
    cmd_tx: UnboundedSender<QueueCommand>,
    snapshot: Arc<Mutex<Vec<JobView>>>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl DownloadManager {
    /// Start the manager thread. `wake` is called whenever queue state changes.
    pub fn spawn(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (cmd_tx, cmd_rx) = unbounded_channel();
        let snapshot: Arc<Mutex<Vec<JobView>>> = Arc::new(Mutex::new(Vec::new()));
        // Nothing in the scratch root belongs to a live job this early — a
        // previous run may have crashed or been closed mid-download.
        let _ = std::fs::remove_dir_all(paths::jobs_temp_root());
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let snap_for_thread = snapshot.clone();
        let wake_for_thread = wake.clone();
        let spawned = std::thread::Builder::new()
            .name("kinet-queue".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                match runtime {
                    Ok(rt) => rt.block_on(manager_loop(cmd_rx, snap_for_thread, wake_for_thread)),
                    Err(err) => tracing::error!("failed to start queue runtime: {err:#}"),
                }
            });
        if let Err(err) = spawned {
            tracing::error!("failed to spawn queue thread: {err:#}");
        }
        Self {
            cmd_tx,
            snapshot,
            wake,
        }
    }

    fn send(&self, cmd: QueueCommand) {
        if self.cmd_tx.send(cmd).is_ok() {
            (self.wake)();
        }
    }

    pub fn enqueue(&self, specs: Vec<JobSpec>) {
        if !specs.is_empty() {
            self.send(QueueCommand::Enqueue(specs));
        }
    }

    pub fn pause(&self, id: JobId) {
        self.send(QueueCommand::Pause(id));
    }

    pub fn resume(&self, id: JobId) {
        self.send(QueueCommand::Resume(id));
    }

    pub fn cancel(&self, id: JobId) {
        self.send(QueueCommand::Cancel(id));
    }

    pub fn retry(&self, id: JobId) {
        self.send(QueueCommand::Retry(id));
    }

    /// Remove a non-active job from the list.
    pub fn remove(&self, id: JobId) {
        self.send(QueueCommand::Remove(id));
    }

    /// Remove all Done / Failed / Canceled jobs.
    pub fn clear_finished(&self) {
        self.send(QueueCommand::ClearFinished);
    }

    pub fn set_concurrency(&self, n: usize) {
        self.send(QueueCommand::SetConcurrency(n));
    }

    /// Current queue snapshot, oldest first.
    pub fn snapshot(&self) -> Vec<JobView> {
        self.snapshot
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }
}

impl Drop for DownloadManager {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(QueueCommand::Shutdown);
    }
}

// ---------------------------------------------------------------- manager ---

fn find_slot(jobs: &mut [Slot], id: JobId) -> Option<&mut Slot> {
    jobs.iter_mut().find(|s| s.view.id == id)
}

fn reset_for_launch(view: &mut JobView) {
    view.status = JobStatus::Queued;
    view.stage = JobStage::Preparing;
    view.downloaded = 0;
    view.total = None;
    view.speed = None;
    view.eta = None;
    view.error = None;
    view.output_path = None;
}

fn publish(snapshot: &Arc<Mutex<Vec<JobView>>>, jobs: &[Slot]) {
    if let Ok(mut guard) = snapshot.lock() {
        guard.clear();
        guard.extend(jobs.iter().map(|s| s.view.clone()));
    }
}

async fn manager_loop(
    mut cmd_rx: UnboundedReceiver<QueueCommand>,
    snapshot: Arc<Mutex<Vec<JobView>>>,
    wake: Arc<dyn Fn() + Send + Sync>,
) {
    let mut jobs: Vec<Slot> = Vec::new();
    let mut next_id: JobId = 1;
    let mut concurrency: usize = 3;
    let (evt_tx, mut evt_rx) = unbounded_channel::<JobEvent>();

    loop {
        select! {
            cmd = cmd_rx.recv() => {
                let Some(cmd) = cmd else { break };
                match cmd {
                    QueueCommand::Enqueue(specs) => {
                        for spec in specs {
                            let id = next_id;
                            next_id += 1;
                            jobs.push(Slot {
                                view: JobView {
                                    id,
                                    spec,
                                    status: JobStatus::Queued,
                                    stage: JobStage::Preparing,
                                    downloaded: 0,
                                    total: None,
                                    speed: None,
                                    eta: None,
                                    output_path: None,
                                    error: None,
                                },
                                ctl: None,
                                temp_dir: paths::jobs_temp_root().join(format!("job-{id}")),
                                attempts: 0,
                            });
                        }
                    }
                    QueueCommand::Pause(id) => {
                        if let Some(slot) = find_slot(&mut jobs, id) {
                            match slot.view.status {
                                JobStatus::Running => {
                                    slot.view.status = JobStatus::Pausing;
                                    slot.view.speed = None;
                                    slot.view.eta = None;
                                    if let Some(ctl) = &slot.ctl {
                                        let _ = ctl.send(JobAction::Pause);
                                    }
                                }
                                JobStatus::Queued => slot.view.status = JobStatus::Paused,
                                _ => {}
                            }
                        }
                    }
                    QueueCommand::Resume(id) => {
                        if let Some(slot) = find_slot(&mut jobs, id) {
                            if matches!(slot.view.status, JobStatus::Paused) {
                                slot.view.status = JobStatus::Queued;
                                slot.view.speed = None;
                                slot.view.eta = None;
                            }
                        }
                    }
                    QueueCommand::Cancel(id) => {
                        if let Some(slot) = find_slot(&mut jobs, id) {
                            match slot.view.status {
                                JobStatus::Running | JobStatus::Pausing => {
                                    slot.view.status = JobStatus::Canceling;
                                    slot.view.speed = None;
                                    slot.view.eta = None;
                                    if let Some(ctl) = &slot.ctl {
                                        let _ = ctl.send(JobAction::Cancel);
                                    }
                                }
                                JobStatus::Queued | JobStatus::Paused | JobStatus::Failed | JobStatus::Canceled => {
                                    remove_temp_dir(&slot.temp_dir);
                                    slot.view.status = JobStatus::Canceled;
                                    slot.view.speed = None;
                                    slot.view.eta = None;
                                }
                                _ => {}
                            }
                        }
                    }
                    QueueCommand::Retry(id) => {
                        if let Some(slot) = find_slot(&mut jobs, id) {
                            if matches!(slot.view.status, JobStatus::Failed | JobStatus::Canceled) {
                                // A failed job keeps its scratch folder so the
                                // retry can continue; a canceled one already
                                // had it removed and starts clean.
                                if slot.view.status == JobStatus::Canceled {
                                    remove_temp_dir(&slot.temp_dir);
                                }
                                reset_for_launch(&mut slot.view);
                            }
                        }
                    }
                    QueueCommand::Remove(id) => {
                        if let Some(pos) = jobs.iter().position(|s| s.view.id == id) {
                            if !jobs[pos].view.status.is_active() {
                                remove_temp_dir(&jobs[pos].temp_dir);
                                jobs.remove(pos);
                            }
                        }
                    }
                    QueueCommand::ClearFinished => {
                        for slot in &jobs {
                            if slot.view.status.is_finished() {
                                remove_temp_dir(&slot.temp_dir);
                            }
                        }
                        jobs.retain(|s| !s.view.status.is_finished());
                    }
                    QueueCommand::SetConcurrency(n) => concurrency = n.clamp(1, 8),
                    QueueCommand::Shutdown => break,
                }
            }
            evt = evt_rx.recv() => {
                let Some(evt) = evt else { break };
                match evt {
                    JobEvent::Line(id, line) => handle_line(&mut jobs, id, &line),
                    JobEvent::Exited(id, code) => {
                        if let Some(slot) = find_slot(&mut jobs, id) {
                            slot.ctl = None;
                            slot.view.speed = None;
                            slot.view.eta = None;
                            if code == Some(0) && slot.view.output_path.is_some() {
                                remove_temp_dir(&slot.temp_dir);
                                slot.view.status = JobStatus::Done;
                                slot.view.stage = JobStage::Processing;
                                slot.view.error = None;
                                if let Some(total) = slot.view.total {
                                    slot.view.downloaded = total;
                                }
                            } else {
                                slot.view.status = JobStatus::Failed;
                                if slot.view.error.is_none() {
                                    slot.view.error = Some(match code {
                                        Some(code) => format!("yt-dlp exited with code {code}"),
                                        None => "yt-dlp was terminated".to_owned(),
                                    });
                                }
                            }
                        }
                    }
                    JobEvent::Paused(id) => {
                        if let Some(slot) = find_slot(&mut jobs, id) {
                            slot.ctl = None;
                            slot.view.status = JobStatus::Paused;
                            slot.view.stage = JobStage::Preparing;
                            slot.view.speed = None;
                            slot.view.eta = None;
                        }
                    }
                    JobEvent::Canceled(id) => {
                        if let Some(slot) = find_slot(&mut jobs, id) {
                            slot.ctl = None;
                            remove_temp_dir(&slot.temp_dir);
                            slot.view.status = JobStatus::Canceled;
                            slot.view.stage = JobStage::Preparing;
                            slot.view.speed = None;
                            slot.view.eta = None;
                        }
                    }
                }
            }
        }

        pump(&mut jobs, concurrency, &evt_tx);
        publish(&snapshot, &jobs);
        (wake)();
    }

    // Shutting down: ask every running job to stop and clear the scratch
    // folders (the queue is not persisted, so nothing here can be resumed).
    for slot in &jobs {
        if let Some(ctl) = &slot.ctl {
            let _ = ctl.send(JobAction::Cancel);
        }
        remove_temp_dir(&slot.temp_dir);
    }
}

/// Start queued jobs while there is spare concurrency.
fn pump(jobs: &mut [Slot], concurrency: usize, evt_tx: &UnboundedSender<JobEvent>) {
    loop {
        let active = jobs.iter().filter(|s| s.view.status.is_active()).count();
        if active >= concurrency {
            break;
        }
        let Some(slot) = jobs.iter_mut().find(|s| s.view.status == JobStatus::Queued) else {
            break;
        };
        let resume = slot.attempts > 0;
        slot.attempts += 1;
        let id = slot.view.id;
        let spec = slot.view.spec.clone();
        let temp_dir = slot.temp_dir.clone();
        let _ = std::fs::create_dir_all(&temp_dir);
        let (ctl_tx, ctl_rx) = unbounded_channel::<JobAction>();
        slot.ctl = Some(ctl_tx);
        slot.view.status = JobStatus::Running;
        slot.view.stage = JobStage::Preparing;
        slot.view.error = None;
        slot.view.speed = None;
        slot.view.eta = None;
        let tx = evt_tx.clone();
        spawn(run_job(id, spec, resume, temp_dir, ctl_rx, tx));
    }
}

fn handle_line(jobs: &mut [Slot], id: JobId, line: &str) {
    let Some(slot) = find_slot(jobs, id) else {
        return;
    };
    let line = line.trim();
    if line.starts_with(PROGRESS_PREFIX) {
        if let Some(upd) = ytdlp::parse_progress(line) {
            tracing::debug!(
                job = id,
                downloaded = upd.downloaded,
                total = ?upd.total,
                speed = ?upd.speed,
                eta = ?upd.eta,
                "progress"
            );
            slot.view.downloaded = upd.downloaded;
            slot.view.total = upd.total;
            slot.view.speed = upd.speed;
            slot.view.eta = upd.eta;
            if !matches!(slot.view.status, JobStatus::Pausing | JobStatus::Canceling) {
                slot.view.stage = JobStage::Downloading;
            }
        }
        return;
    }
    if line.starts_with(FILE_PREFIX) {
        if let Some(path) = ytdlp::parse_file_line(line) {
            tracing::debug!(job = id, "file reported: {path}");
            slot.view.output_path = Some(PathBuf::from(path.trim_matches('"')));
        }
        return;
    }
    if let Some(rest) = line.strip_prefix("ERROR:") {
        let msg = rest.trim();
        if !msg.is_empty() {
            slot.view.error = Some(msg.to_owned());
        }
        return;
    }
    if line.starts_with('[') {
        if line.contains("has already been downloaded") && !slot.view.status.is_active() {
            slot.view.stage = JobStage::Downloading;
        }
        return;
    }
    if line.starts_with('[') {
        let tag = line[1..].split(']').next().unwrap_or("");
        let processing = matches!(
            tag,
            "Merger"
                | "ExtractAudio"
                | "VideoRemuxer"
                | "VideoConvertor"
                | "EmbedThumbnail"
                | "EmbedSubtitle"
                | "Metadata"
                | "SponsorBlock"
                | "FixupM3u8"
                | "FixupM4a"
                | "SubtitlesConvertor"
                | "ThumbnailsConvertor"
                | "ModifyChapters"
        );
        if processing {
            slot.view.stage = JobStage::Processing;
        }
    }
}

/// Delete a job's scratch folder. Finished media has already been moved to the
/// download root, so this only ever removes partial or intermediate files.
fn remove_temp_dir(dir: &Path) {
    if !dir.as_os_str().is_empty() {
        let _ = std::fs::remove_dir_all(dir);
    }
}

// -------------------------------------------------------------- job runner ---

async fn kill_tree(pid: Option<u32>) -> bool {
    let Some(pid) = pid else {
        return false;
    };
    let mut cmd = Command::new("taskkill");
    cmd.args(["/PID", &pid.to_string(), "/T", "/F"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.status().await.map(|s| s.success()).unwrap_or(false)
}

async fn read_stream<R: AsyncRead + Unpin>(id: JobId, reader: R, evt_tx: UnboundedSender<JobEvent>) {
    let mut reader = BufReader::new(reader);
    let mut buf: Vec<u8> = Vec::with_capacity(512);
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let text = String::from_utf8_lossy(&buf);
                let line = text.trim_end_matches(['\r', '\n']);
                if !line.is_empty() && evt_tx.send(JobEvent::Line(id, line.to_owned())).is_err() {
                    break;
                }
            }
        }
    }
}

async fn join_readers(handles: Vec<tokio::task::JoinHandle<()>>) {
    for handle in handles {
        let _ = handle.await;
    }
}

async fn run_job(
    id: JobId,
    spec: JobSpec,
    resume: bool,
    temp_dir: PathBuf,
    mut ctl_rx: UnboundedReceiver<JobAction>,
    evt_tx: UnboundedSender<JobEvent>,
) {
    let fail = |message: String| {
        let _ = evt_tx.send(JobEvent::Line(id, format!("ERROR: {message}")));
        let _ = evt_tx.send(JobEvent::Exited(id, Some(1)));
    };

    // Defence in depth: never hand anything but a validated YouTube link to
    // yt-dlp, even if a job was queued from a stale history row.
    if !crate::urls::is_youtube_url(&spec.url) {
        fail("Only YouTube links can be downloaded".to_owned());
        return;
    }

    let Some(ytdlp) = paths::find_binary("yt-dlp") else {
        fail("yt-dlp is not installed. Open Settings to install the engine.".to_owned());
        return;
    };
    let ffmpeg_dir = paths::find_binary("ffmpeg").and_then(|p| p.parent().map(Path::to_path_buf));
    let args = ytdlp::build_args(&spec, ffmpeg_dir.as_deref(), resume, Some(&temp_dir));

    let mut cmd = Command::new(&ytdlp);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) => {
            fail(format!("could not start yt-dlp: {err}"));
            return;
        }
    };
    let pid = child.id();
    // Keep yt-dlp (and any FFmpeg children) tied to Kinet's lifetime even if
    // the app is force-closed or crashes.
    let _job_guard = pid.and_then(KillOnCloseJob::attach);
    tracing::debug!(job = id, pid = ?pid, "spawned yt-dlp (resume={resume})");
    let started = std::time::Instant::now();

    let mut readers = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        readers.push(spawn(read_stream(id, stdout, evt_tx.clone())));
    }
    if let Some(stderr) = child.stderr.take() {
        readers.push(spawn(read_stream(id, stderr, evt_tx.clone())));
    }

    loop {
        select! {
            status = child.wait() => {
                let code = status.ok().and_then(|s| s.code());
                tracing::debug!(job = id, ?code, elapsed_s = started.elapsed().as_secs_f32(), "yt-dlp exited");
                join_readers(readers).await;
                let _ = evt_tx.send(JobEvent::Exited(id, code));
                return;
            }
            action = ctl_rx.recv() => {
                match action {
                    Some(JobAction::Pause) => {
                        let _ = kill_tree(pid).await;
                        let status = child.wait().await.ok();
                        join_readers(readers).await;
                        if matches!(&status, Some(s) if s.success()) {
                            // Finished just as the pause arrived: treat as completion.
                            let _ = evt_tx.send(JobEvent::Exited(id, Some(0)));
                        } else {
                            let _ = evt_tx.send(JobEvent::Paused(id));
                        }
                        return;
                    }
                    Some(JobAction::Cancel) => {
                        let _ = kill_tree(pid).await;
                        let _ = child.wait().await;
                        join_readers(readers).await;
                        let _ = evt_tx.send(JobEvent::Canceled(id));
                        return;
                    }
                    None => {
                        // Manager went away: make sure the child dies too.
                        let _ = kill_tree(pid).await;
                        let _ = child.wait().await;
                        join_readers(readers).await;
                        return;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_helpers() {
        assert!(JobStatus::Running.is_active());
        assert!(JobStatus::Canceling.is_active());
        assert!(!JobStatus::Paused.is_active());
        assert!(JobStatus::Paused.is_pending());
        assert!(!JobStatus::Done.is_pending());
        assert!(JobStatus::Done.is_finished());
        assert!(JobStatus::Failed.is_finished());
        assert!(!JobStatus::Queued.is_finished());
        assert_eq!(JobStatus::Running.label(), "DOWNLOADING");
    }

    #[test]
    fn remove_temp_dir_cleans_scratch_folder_only() {
        let root = std::env::temp_dir().join(format!("kinet-scratch-test-{}", std::process::id()));
        let scratch = root.join("job-1");
        let output = root.join("output");
        std::fs::create_dir_all(&scratch).unwrap();
        std::fs::create_dir_all(&output).unwrap();
        std::fs::write(scratch.join("video.f137.mp4.part"), b"partial").unwrap();
        std::fs::write(scratch.join("video.jpg"), b"thumb").unwrap();
        std::fs::write(output.join("video.mp4"), b"finished").unwrap();

        remove_temp_dir(&scratch);
        assert!(!scratch.exists());
        assert!(output.join("video.mp4").exists());

        // A missing or empty path must never panic or delete anything.
        remove_temp_dir(&scratch);
        remove_temp_dir(Path::new(""));
        let _ = std::fs::remove_dir_all(&root);
    }
}
