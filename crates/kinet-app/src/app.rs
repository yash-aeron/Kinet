//! Application state, window chrome (title bar, nav rail, toasts) and the
//! `eframe::App` entry point.
//!
//! The UI repaints on demand: only while something is actually moving (hover
//! fades, toasts, pending saves or clipboard polling) does the app ask for
//! another frame.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use eframe::egui::{
    self, Align, Align2, Color32, CursorIcon, Id, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke, Vec2,
};
use kinet_core::binaries::{self, ProvisionEvent};
use kinet_core::presets::Preset;
use kinet_core::probe::{self, ProbeItem, ProbeResult};
use std::collections::HashSet;

use kinet_core::history::{History, HistoryEntry};
use kinet_core::queue::{DownloadManager, JobId, JobStatus, JobView};
use kinet_core::settings::Settings;
use kinet_core::ytdlp::{self, JobOptions, JobSpec};

use crate::theme::{self, font, Weight};
use crate::widgets::{self, Icon};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Home,
    Downloads,
    Playlist,
    History,
    Settings,
}

impl Screen {
    pub fn title(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Downloads => "Downloads",
            Screen::Playlist => "Playlist",
            Screen::History => "History",
            Screen::Settings => "Settings",
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warn,
    Error,
}

pub struct Toast {
    #[allow(dead_code)]
    pub id: u64,
    pub kind: ToastKind,
    pub text: String,
    pub born: f64,
    pub life: f64,
}

/// Live provisioning progress for the engine tools.
#[derive(Clone, Debug, Default)]
pub struct ProvisionProgress {
    pub tool: String,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub verifying: bool,
}

impl ProvisionProgress {
    /// `(caption, fraction)` for progress bars and compact status lines.
    pub fn caption(&self) -> (String, f32) {
        if self.verifying {
            return ("Verifying checksum…".to_owned(), 1.0);
        }
        match self.total {
            Some(total) if total > 0 => {
                let frac = (self.downloaded as f32 / total as f32).clamp(0.0, 1.0);
                (format!("Fetching {} · {}%", self.tool, (frac * 100.0).round() as u32), frac)
            }
            _ => (
                format!("Fetching {} · {}", self.tool, ytdlp::format_bytes(self.downloaded)),
                0.0,
            ),
        }
    }
}

/// Which engine binaries are available right now, and whether provisioning is
/// currently running.
#[derive(Clone, Debug, Default)]
pub struct EngineState {
    pub yt_dlp: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
    pub provisioning: Option<ProvisionProgress>,
}

impl EngineState {
    pub fn refresh(&mut self) {
        self.yt_dlp = kinet_core::paths::find_binary("yt-dlp");
        self.ffmpeg = kinet_core::paths::find_binary("ffmpeg");
    }

    pub fn ytdlp_ready(&self) -> bool {
        self.yt_dlp.is_some()
    }

    pub fn ffmpeg_ready(&self) -> bool {
        self.ffmpeg.is_some()
    }

    pub fn ready(&self) -> bool {
        self.ytdlp_ready() && self.ffmpeg_ready()
    }

    pub fn missing(&self) -> bool {
        !self.ready()
    }
}

pub struct KinetApp {
    pub settings: Settings,
    pub screen: Screen,
    pub now: f64,
    pub preset: Preset,
    pub url: String,
    pub show_advanced: bool,
    pub toasts: Vec<Toast>,
    next_toast_id: u64,
    clipboard_last: String,
    clipboard_next_poll: f64,
    save_deadline: Option<f64>,
    /// Engine binary status and provisioning progress.
    pub engine: EngineState,
    /// Latest queue snapshot from the manager.
    pub jobs: Vec<JobView>,
    /// URL currently being probed (if any).
    pub probing: Option<String>,
    /// Result of the last playlist probe, shown on the Playlist screen.
    pub playlist: Option<ProbeResult>,
    pub playlist_sel: Vec<bool>,
    /// Link submitted while the engine was still installing.
    pub pending_url: Option<String>,
    pub(crate) manager: DownloadManager,
    pub history: Option<History>,
    pub history_entries: Vec<HistoryEntry>,
    pub history_filter: String,
    recorded: HashSet<JobId>,
    probe_rx: Option<Receiver<Result<ProbeResult, String>>>,
    provision_rx: Option<Receiver<ProvisionEvent>>,
    last_concurrency: usize,
    /// Debug-only scripted commands (`KINET_DEV="submit@0.3;pause@4"`).
    #[cfg(debug_assertions)]
    dev_script: Vec<(f64, String)>,
    #[cfg(debug_assertions)]
    dev_started: Option<f64>,
}

/// Parse `KINET_DEV` commands like `submit@0.3; pause@4; resume@6`.
#[cfg(debug_assertions)]
fn parse_dev_script(raw: &str) -> Vec<(f64, String)> {
    let mut cmds: Vec<(f64, String)> = raw
        .split(';')
        .filter_map(|part| {
            let (name, at) = part.trim().split_once('@')?;
            let at = at.trim().parse::<f64>().ok()?;
            Some((at.max(0.0), name.trim().to_owned()))
        })
        .collect();
    cmds.sort_by(|a, b| a.0.total_cmp(&b.0));
    cmds
}

impl KinetApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);
        egui_extras::install_image_loaders(&cc.egui_ctx);

        let settings = Settings::load();
        let preset = settings.default_preset;
        // Dev convenience: KINET_SCREEN=settings|downloads|playlist|history|home
        let screen = match std::env::var("KINET_SCREEN").unwrap_or_default().as_str() {
            "settings" => Screen::Settings,
            "downloads" => Screen::Downloads,
            "playlist" => Screen::Playlist,
            "history" => Screen::History,
            _ => Screen::Home,
        };

        let history = History::open().map_err(|e| tracing::warn!("history db: {e}")).ok();
        let wake_ctx = cc.egui_ctx.clone();
        let manager = DownloadManager::spawn(move || wake_ctx.request_repaint());
        manager.set_concurrency(settings.concurrency);

        let mut engine = EngineState::default();
        engine.refresh();
        let dev_url = std::env::var("KINET_URL")
            .ok()
            .filter(|u| !u.trim().is_empty())
            .unwrap_or_default();

        let mut app = Self {
            settings,
            screen,
            now: 0.0,
            preset,
            url: dev_url,
            show_advanced: false,
            toasts: Vec::new(),
            next_toast_id: 1,
            clipboard_last: String::new(),
            clipboard_next_poll: 0.0,
            save_deadline: None,
            engine,
            jobs: Vec::new(),
            probing: None,
            playlist: None,
            playlist_sel: Vec::new(),
            pending_url: None,
            manager,
            history,
            history_entries: Vec::new(),
            history_filter: String::new(),
            recorded: HashSet::new(),
            probe_rx: None,
            provision_rx: None,
            last_concurrency: 0,
            #[cfg(debug_assertions)]
            dev_script: std::env::var("KINET_DEV")
                .map(|raw| parse_dev_script(&raw))
                .unwrap_or_default(),
            #[cfg(debug_assertions)]
            dev_started: None,
        };
        app.last_concurrency = app.settings.concurrency;
        app.refresh_history();

        // Engine runs entirely standalone: fetch yt-dlp (and FFmpeg if missing)
        // into %APPDATA%\Kinet\bin on launch.
        if app.engine.missing() {
            app.start_provisioning(&cc.egui_ctx);
        }
        app
    }

    pub(crate) fn refresh_history(&mut self) {
        if let Some(h) = &self.history {
            self.history_entries = h.list(&self.history_filter).unwrap_or_default();
        }
    }

    /// Persist each newly completed job once.
    fn record_finished(&mut self) {
        let mut added = false;
        for j in self.jobs.iter().filter(|j| j.status == JobStatus::Done) {
            if !self.recorded.insert(j.id) {
                continue;
            }
            let Some(h) = &self.history else { continue };
            let entry = HistoryEntry {
                id: 0,
                title: j.display_title().to_owned(),
                channel: j.spec.channel.clone(),
                url: j.spec.url.clone(),
                thumbnail: j.spec.thumbnail.clone(),
                preset: j.spec.preset.label().to_owned(),
                path: j.output_path.clone(),
                finished_at: chrono::Utc::now().timestamp(),
            };
            added |= h.add(&entry).is_ok();
        }
        if added {
            self.refresh_history();
        }
    }

    /// Kick off background provisioning for the missing engine tools.
    pub fn start_provisioning(&mut self, ctx: &egui::Context) {
        if self.engine.provisioning.is_some() || !self.engine.missing() {
            return;
        }
        self.engine.refresh();
        let first = if !self.engine.ytdlp_ready() { "yt-dlp" } else { "FFmpeg" };
        self.engine.provisioning = Some(ProvisionProgress {
            tool: first.to_owned(),
            ..Default::default()
        });
        let wake_ctx = ctx.clone();
        self.provision_rx = Some(binaries::spawn_provisioning(move || wake_ctx.request_repaint()));
        ctx.request_repaint();
    }

    fn poll_provisioning(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.provision_rx else {
            return;
        };
        let mut events = Vec::new();
        let mut disconnected = false;
        loop {
            match rx.try_recv() {
                Ok(ev) => events.push(ev),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
        for ev in events {
            self.handle_provision_event(ev, ctx);
        }
        if disconnected {
            self.provision_rx = None;
            if self.engine.provisioning.take().is_some() {
                self.engine.refresh();
                self.toast(ToastKind::Error, "Engine setup stopped unexpectedly — retry from Settings");
            }
        }
    }

    fn handle_provision_event(&mut self, ev: ProvisionEvent, ctx: &egui::Context) {
        match ev {
            ProvisionEvent::Started { tool, total } => {
                self.engine.provisioning = Some(ProvisionProgress {
                    tool: tool.to_owned(),
                    downloaded: 0,
                    total,
                    verifying: false,
                });
            }
            ProvisionEvent::Progress {
                tool,
                downloaded,
                total,
            } => {
                let p = self.engine.provisioning.get_or_insert_with(|| ProvisionProgress {
                    tool: tool.to_owned(),
                    ..Default::default()
                });
                p.tool = tool.to_owned();
                p.downloaded = downloaded;
                if total.is_some() {
                    p.total = total;
                }
                p.verifying = false;
            }
            ProvisionEvent::Verifying { tool } => {
                let p = self.engine.provisioning.get_or_insert_with(|| ProvisionProgress {
                    tool: tool.to_owned(),
                    ..Default::default()
                });
                p.tool = tool.to_owned();
                p.verifying = true;
                if let Some(total) = p.total {
                    p.downloaded = total;
                }
            }
            ProvisionEvent::Installed { tool, .. } => {
                self.engine.refresh();
                let name = if tool == "yt-dlp" { "yt-dlp" } else { "FFmpeg" };
                self.toast(ToastKind::Success, format!("{name} installed and verified"));
            }
            ProvisionEvent::Failed { tool, error } => {
                tracing::warn!("{tool} provisioning failed: {error}");
                self.toast(ToastKind::Error, format!("{tool} install failed — {error}"));
            }
            ProvisionEvent::Finished { yt_dlp_ok, .. } => {
                self.engine.provisioning = None;
                self.provision_rx = None;
                self.engine.refresh();
                if let Some(url) = self.pending_url.take() {
                    if yt_dlp_ok {
                        self.start_probe(url, ctx);
                    } else {
                        self.toast(
                            ToastKind::Error,
                            "Link dropped — the download engine isn't installed yet",
                        );
                    }
                }
            }
        }
    }

    /// Probe a YouTube link on a background thread and queue / open the result.
    pub fn start_probe(&mut self, url: String, ctx: &egui::Context) {
        if self.probing.is_some() {
            self.toast(ToastKind::Info, "Still reading the previous link…");
            return;
        }
        if !self.engine.ytdlp_ready() {
            self.pending_url = Some(url);
            if self.engine.provisioning.is_none() {
                self.start_provisioning(ctx);
                if self.engine.provisioning.is_none() {
                    self.pending_url = None;
                    self.toast(ToastKind::Error, "yt-dlp is unavailable — reinstall the engine in Settings");
                }
            }
            if self.pending_url.is_some() {
                self.toast(
                    ToastKind::Info,
                    "Installing the download engine first — the link starts on its own",
                );
            }
            return;
        }
        self.probing = Some(url.clone());
        let cookies = self
            .settings
            .cookies_browser
            .ytdlp_key()
            .map(str::to_owned);
        let extra = self.settings.extra_args.clone();
        let wake_ctx = ctx.clone();
        self.probe_rx = Some(probe::spawn_probe(url, cookies, extra, move || {
            wake_ctx.request_repaint()
        }));
        ctx.request_repaint();
    }

    fn poll_probe(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.probe_rx else {
            return;
        };
        let outcome = match rx.try_recv() {
            Ok(res) => res,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("Link check stopped unexpectedly".to_owned()),
        };
        self.probe_rx = None;
        self.probing = None;
        tracing::debug!("probe finished: {outcome:?}");
        match outcome {
            Err(message) => {
                self.toast(ToastKind::Error, format!("Couldn't read that link — {message}"));
            }
            Ok(result) if result.is_playlist() => {
                let count = result.entries.len();
                let title = result.title.clone();
                self.playlist_sel = vec![true; count];
                self.playlist = Some(result);
                self.screen = Screen::Playlist;
                self.toast(
                    ToastKind::Info,
                    format!("Playlist “{title}” — {count} videos found"),
                );
            }
            Ok(result) => {
                let Some(item) = result.entries.first() else {
                    self.toast(ToastKind::Error, "yt-dlp found no playable video at that link");
                    return;
                };
                let spec = self.build_job(item, None, None, result.channel.as_deref());
                let title = spec.title.clone();
                self.manager.enqueue(vec![spec]);
                self.screen = Screen::Downloads;
                self.toast(ToastKind::Success, format!("Queued “{title}”"));
                ctx.request_repaint();
            }
        }
    }

    /// Snapshot the current settings into a `JobSpec` for one probed item.
    pub fn build_job(
        &self,
        item: &ProbeItem,
        playlist: Option<&str>,
        index: Option<usize>,
        fallback_channel: Option<&str>,
    ) -> JobSpec {
        JobSpec {
            url: item.url.clone(),
            video_id: item.id.clone(),
            title: item.title.clone(),
            channel: item
                .channel
                .clone()
                .or_else(|| fallback_channel.map(str::to_owned)),
            playlist: playlist.map(str::to_owned),
            index,
            duration: item.duration,
            thumbnail: item.thumbnail.clone(),
            preset: self.preset,
            custom_format: self.settings.custom_format.clone(),
            extra_args: self.settings.extra_args.clone(),
            output_root: self.settings.download_root_path(),
            template: self.settings.template.clone(),
            options: JobOptions::from_settings(&self.settings),
        }
    }

    /// Number of unfinished jobs (sidebar badge).
    pub fn pending_jobs(&self) -> u32 {
        self.jobs.iter().filter(|j| j.status.is_pending()).count() as u32
    }

    /// Debug builds can drive the UI from `KINET_DEV` so smoke tests never
    /// need synthetic mouse input on the desktop.
    #[cfg(debug_assertions)]
    fn run_dev_script(&mut self, ctx: &egui::Context, now: f64) {
        if self.dev_script.is_empty() {
            return;
        }
        let start = *self.dev_started.get_or_insert(now);
        while let Some((at, cmd)) = self.dev_script.first().cloned() {
            let elapsed = now - start;
            if elapsed < at {
                ctx.request_repaint_after(Duration::from_secs_f64((at - elapsed).max(0.0)));
                break;
            }
            self.dev_script.remove(0);
            self.run_dev_command(&cmd, ctx);
        }
    }

    #[cfg(debug_assertions)]
    fn run_dev_command(&mut self, cmd: &str, ctx: &egui::Context) {
        let first_job = self.jobs.first().map(|j| j.id);
        tracing::info!("dev command: {cmd}");
        match cmd {
            "submit" => self.submit_url(ctx),
            "pause" => {
                if let Some(id) = first_job {
                    self.manager.pause(id);
                }
            }
            "resume" => {
                if let Some(id) = first_job {
                    self.manager.resume(id);
                }
            }
            "cancel" => {
                if let Some(id) = first_job {
                    self.manager.cancel(id);
                }
            }
            "retry" => {
                if let Some(id) = first_job {
                    self.manager.retry(id);
                }
            }
            "clear" => self.manager.clear_finished(),
            "home" => self.screen = Screen::Home,
            "downloads" => self.screen = Screen::Downloads,
            "playlist" => self.screen = Screen::Playlist,
            "history" => self.screen = Screen::History,
            "settings" => self.screen = Screen::Settings,
            other => tracing::warn!("unknown KINET_DEV command: {other}"),
        }
        ctx.request_repaint();
    }

    pub fn toast(&mut self, kind: ToastKind, text: impl Into<String>) {
        let id = self.next_toast_id;
        self.next_toast_id += 1;
        let life = match kind {
            ToastKind::Error => 6.0,
            _ => 4.0,
        };
        self.toasts.push(Toast {
            id,
            kind,
            text: text.into(),
            born: self.now,
            life,
        });
        if self.toasts.len() > 5 {
            self.toasts.remove(0);
        }
    }

    /// Debounced settings save.
    pub fn schedule_save(&mut self, ctx: &egui::Context) {
        self.save_deadline = Some(self.now + 0.35);
        ctx.request_repaint_after(Duration::from_millis(400));
    }

    fn begin_frame(&mut self, ctx: &egui::Context, now: f64) {
        self.now = now;

        // Engine provisioning + link probing workers.
        self.poll_provisioning(ctx);
        self.poll_probe(ctx);

        // Queue settings + snapshot.
        if self.last_concurrency != self.settings.concurrency {
            self.last_concurrency = self.settings.concurrency;
            self.manager.set_concurrency(self.last_concurrency);
        }
        self.jobs = self.manager.snapshot();
        self.record_finished();
        #[cfg(debug_assertions)]
        self.run_dev_script(ctx, now);

        // Clipboard auto-detect (throttled). Only wakes the app when enabled.
        if self.settings.clipboard_watch {
            if now >= self.clipboard_next_poll {
                self.clipboard_next_poll = now + 0.65;
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    if let Ok(text) = cb.get_text() {
                        let t = text.trim().to_owned();
                        if t != self.clipboard_last {
                            self.clipboard_last = t.clone();
                            if is_youtube_url(&t) && self.url.trim() != t {
                                self.url = t;
                                self.toast(ToastKind::Info, "YouTube link detected in clipboard");
                            }
                        }
                    }
                }
            }
            if let Some(remaining) = (self.clipboard_next_poll - now).max(0.0).into() {
                let remaining: f64 = remaining;
                ctx.request_repaint_after(Duration::from_secs_f64(remaining));
            }
        }

        // Flush pending settings write.
        if let Some(deadline) = self.save_deadline {
            if now >= deadline {
                self.save_deadline = None;
                if let Err(err) = self.settings.save() {
                    tracing::warn!("failed to save settings: {err:#}");
                }
            } else {
                ctx.request_repaint_after(Duration::from_secs_f64((deadline - now).max(0.0)));
            }
        }
    }

    /// Edge hit-testing for the frameless window resize handles.
    fn window_resize(&mut self, ctx: &egui::Context) {
        use egui::viewport::ResizeDirection as Dir;
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if maximized {
            return;
        }
        let Some(pos) = ctx.pointer_hover_pos() else {
            return;
        };
        let screen = ctx.viewport_rect();
        let edge = 6.0_f32;
        let left = pos.x - screen.left() < edge;
        let right = screen.right() - pos.x < edge;
        let top = pos.y - screen.top() < edge;
        let bottom = screen.bottom() - pos.y < edge;

        let (dir, cursor) = match (left, right, top, bottom) {
            (true, _, true, _) => (Some(Dir::NorthWest), CursorIcon::ResizeNwSe),
            (_, true, true, _) => (Some(Dir::NorthEast), CursorIcon::ResizeNeSw),
            (true, _, _, true) => (Some(Dir::SouthWest), CursorIcon::ResizeNeSw),
            (_, true, _, true) => (Some(Dir::SouthEast), CursorIcon::ResizeNwSe),
            (true, _, _, _) => (Some(Dir::West), CursorIcon::ResizeHorizontal),
            (_, true, _, _) => (Some(Dir::East), CursorIcon::ResizeHorizontal),
            (_, _, true, _) => (Some(Dir::North), CursorIcon::ResizeVertical),
            (_, _, _, true) => (Some(Dir::South), CursorIcon::ResizeVertical),
            _ => (None, CursorIcon::Default),
        };
        if let Some(dir) = dir {
            ctx.set_cursor_icon(cursor);
            let pressed = ctx.input(|i| i.pointer.primary_pressed());
            if pressed {
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
            }
        }
    }

    fn titlebar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        egui::Panel::top("kinet-titlebar")
            .frame(egui::Frame::NONE.fill(theme::BG).inner_margin(Margin::symmetric(14, 0)))
            .exact_size(42.0)
            .show(ui, |ui| {
                let bar = ui.max_rect();
                let drag_rect = Rect::from_min_max(
                    bar.left_top(),
                    Pos2::new((bar.right() - 138.0).max(bar.left()), bar.bottom()),
                );
                let drag = ui.interact(drag_rect, Id::unique("kinet-drag"), Sense::click_and_drag());
                if drag.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                if drag.double_clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                }

                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    // Brand mark: solid accent tile with a knocked-out download glyph.
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                    ui.painter().rect_filled(r, 6.0, theme::ACCENT);
                    widgets::paint_icon(
                        ui.painter(),
                        Rect::from_center_size(r.center(), Vec2::splat(13.0)),
                        Icon::Download,
                        theme::ON_ACCENT,
                        2.1,
                    );
                    ui.label(
                        RichText::new("Kinet")
                            .font(font(Weight::Semi, 14.0))
                            .color(theme::TEXT),
                    );
                    ui.add_space(2.0);
                    let (sep, _) = ui.allocate_exact_size(Vec2::new(1.0, 14.0), Sense::hover());
                    ui.painter().rect_filled(sep, 0.0, theme::HAIRLINE);
                    ui.label(
                        RichText::new(self.screen.title().to_ascii_uppercase())
                            .font(font(Weight::MonoMed, 10.5))
                            .color(theme::TEXT_3),
                    );

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if win_button(ui, Icon::Close, true).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        let max_icon = if maximized { Icon::Restore } else { Icon::Maximize };
                        if win_button(ui, max_icon, false).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                        }
                        if win_button(ui, Icon::Minimize, false).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        }
                    });
                });
            });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context) {
        let mut clicked: Option<Screen> = None;
        let pending = self.pending_jobs();
        egui::Panel::left("kinet-rail")
            .resizable(false)
            .show_separator_line(true)
            .frame(
                egui::Frame::NONE
                    .fill(theme::SURFACE)
                    .inner_margin(Margin {
                        left: 14,
                        right: 14,
                        top: 16,
                        bottom: 14,
                    }),
            )
            .exact_size(224.0)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("LIBRARY")
                            .font(font(Weight::MonoMed, 10.5))
                            .color(theme::TEXT_3),
                    );
                });
                ui.add_space(6.0);

                let active: u32 = pending;

                if widgets::nav_item(ui, Icon::Home, "Home", self.screen == Screen::Home, None).clicked() {
                    clicked = Some(Screen::Home);
                }
                if widgets::nav_item(
                    ui,
                    Icon::Download,
                    "Downloads",
                    self.screen == Screen::Downloads,
                    (active > 0).then_some(active),
                )
                .clicked()
                {
                    clicked = Some(Screen::Downloads);
                }
                if widgets::nav_item(ui, Icon::Playlist, "Playlist", self.screen == Screen::Playlist, None)
                    .clicked()
                {
                    clicked = Some(Screen::Playlist);
                }
                if widgets::nav_item(ui, Icon::History, "History", self.screen == Screen::History, None)
                    .clicked()
                {
                    clicked = Some(Screen::History);
                }

                // Pin Settings + the engine card to the bottom without relying on
                // a bottom-up layout (which stretches Frame content unpredictably).
                let card_reserve = if self.engine.provisioning.is_some() { 146.0 } else { 168.0 };
                let spacer = (ui.available_height() - card_reserve - 36.0 - 18.0).max(0.0);
                ui.add_space(spacer);
                if widgets::nav_item(
                    ui,
                    Icon::Settings,
                    "Settings",
                    self.screen == Screen::Settings,
                    None,
                )
                .clicked()
                {
                    clicked = Some(Screen::Settings);
                }
                ui.add_space(8.0);
                self.engine_card(ui);
                ui.add_space(10.0);
            });
        if let Some(screen) = clicked {
            self.screen = screen;
        }
    }

    /// Compact engine status block pinned above Settings in the sidebar.
    fn engine_card(&mut self, ui: &mut egui::Ui) {
        let ytdlp_ok = self.engine.ytdlp_ready();
        let ffmpeg_ok = self.engine.ffmpeg_ready();
        let provisioning = self.engine.provisioning.clone();
        let mut go_settings = false;
        let w = ui.available_width();
        egui::Frame::new()
            .fill(theme::BG)
            .stroke(Stroke::new(1.0, theme::HAIRLINE))
            .corner_radius(egui::CornerRadius::same(10))
            .inner_margin(Margin::same(11))
            .show(ui, |ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new((w - 24.0).max(100.0), 10.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_width((w - 24.0).max(100.0));
                        ui.spacing_mut().item_spacing.y = 5.0;
                        ui.label(
                            RichText::new("ENGINE")
                                .font(font(Weight::MonoMed, 10.0))
                                .color(theme::TEXT_3),
                        );
                        engine_row(ui, "yt-dlp", ytdlp_ok);
                        engine_row(ui, "FFmpeg", ffmpeg_ok);
                        ui.add_space(3.0);
                        if let Some(p) = &provisioning {
                            let (caption, frac) = p.caption();
                            let (rect, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 3.0),
                                Sense::hover(),
                            );
                            theme::paint_progress_bar(ui.painter(), rect, frac);
                            ui.label(
                                RichText::new(caption)
                                    .font(font(Weight::Mono, 10.0))
                                    .color(theme::TEXT_2),
                            );
                        } else {
                            ui.horizontal(|ui| {
                                let label = if ytdlp_ok && ffmpeg_ok { "Manage" } else { "Set up" };
                                if widgets::ghost_button(ui, label, Some(Icon::ChevronRight), true)
                                    .clicked()
                                {
                                    go_settings = true;
                                }
                            });
                        }
                    },
                );
            });
        if go_settings {
            self.screen = Screen::Settings;
        }
    }

    fn toasts(&mut self, ctx: &egui::Context, now: f64) {
        self.toasts.retain(|t| now < t.born + t.life);
        if self.toasts.is_empty() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(40));

        // Fixed metrics: long titles wrap inside a known text column instead
        // of pushing the card widest or sliding under the icon.
        const MAX_TEXT_W: f32 = 360.0;
        const PAD_X: f32 = 14.0;
        const PAD_Y: f32 = 11.0;
        const ICON: f32 = 16.0;
        const GAP: f32 = 10.0;

        egui::Area::new(Id::unique("kinet-toasts"))
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-22.0, -22.0))
            .order(egui::Order::Tooltip)
            .interactable(false)
            .show(ctx, |ui| {
                ui.with_layout(Layout::bottom_up(Align::RIGHT), |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    for t in &self.toasts {
                        let remaining = t.life as f32 - (now - t.born) as f32;
                        let fade = (remaining / 0.35).clamp(0.0, 1.0);
                        let (icon, tint) = match t.kind {
                            ToastKind::Info => (Icon::Info, theme::INFO),
                            ToastKind::Success => (Icon::Check, theme::SUCCESS),
                            ToastKind::Warn => (Icon::Alert, theme::WARN),
                            ToastKind::Error => (Icon::Alert, theme::DANGER),
                        };
                        // Lay the text out manually so wrapping, card width
                        // and the icon column are exact rather than
                        // negotiated with the surrounding bottom-up layout.
                        let galley = ui.painter().layout(
                            t.text.clone(),
                            font(Weight::Med, 13.0),
                            theme::TEXT,
                            MAX_TEXT_W,
                        );
                        let text_size = galley.size();
                        let w = PAD_X * 2.0 + ICON + GAP + text_size.x;
                        let h = (PAD_Y * 2.0 + text_size.y).max(42.0);
                        ui.multiply_opacity(fade);
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
                        let p = ui.painter();
                        p.rect_filled(rect, 10.0, theme::SURFACE_HI);
                        p.rect_stroke(
                            rect,
                            10.0,
                            Stroke::new(1.0, theme::HAIRLINE_HI),
                            egui::StrokeKind::Inside,
                        );
                        let icon_rect = Rect::from_center_size(
                            Pos2::new(rect.left() + PAD_X + ICON * 0.5, rect.center().y),
                            Vec2::splat(ICON),
                        );
                        widgets::paint_icon(p, icon_rect, icon, tint, 1.8);
                        let text_pos = Pos2::new(
                            rect.left() + PAD_X + ICON + GAP,
                            rect.center().y - text_size.y * 0.5,
                        );
                        p.galley(text_pos, galley, theme::TEXT);
                    }
                });
            });
    }
}

fn engine_row(ui: &mut egui::Ui, name: &str, ok: bool) {
    ui.horizontal(|ui| {
        let (dot, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
        if ok {
            ui.painter().circle_filled(dot.center(), 3.2, theme::SUCCESS);
        } else {
            ui.painter()
                .circle_stroke(dot.center(), 3.2, Stroke::new(1.3, theme::WARN));
        }
        ui.label(
            RichText::new(name)
                .font(font(Weight::Med, 12.5))
                .color(theme::TEXT_2),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(if ok { "ready" } else { "missing" })
                    .font(font(Weight::Mono, 10.5))
                    .color(if ok { theme::TEXT_3 } else { theme::WARN }),
            );
        });
    });
}

fn win_button(ui: &mut egui::Ui, icon: Icon, close: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(42.0, 28.0), Sense::click());
    let hover = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.10);
    let p = ui.painter();
    if hover > 0.01 {
        let bg = if close {
            Color32::from_rgb(0xE5, 0x3E, 0x4E)
        } else {
            theme::SURFACE_HOVER
        };
        p.rect_filled(rect, 7.0, theme::a(bg, hover));
    }
    let fg = if close && hover > 0.5 {
        Color32::WHITE
    } else {
        theme::mix(theme::TEXT_2, theme::TEXT, hover)
    };
    widgets::paint_icon(
        p,
        Rect::from_center_size(rect.center(), Vec2::splat(14.0)),
        icon,
        fg,
        1.6,
    );
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn is_youtube_url(text: &str) -> bool {
    let t = text.trim();
    if t.contains('\n') || t.len() > 2048 || t.contains(' ') {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    lower.starts_with("https://")
        && (lower.contains("youtube.com/")
            || lower.contains("youtu.be/")
            || lower.contains("youtube.com/watch")
            || lower.contains("music.youtube.com/"))
}

impl eframe::App for KinetApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        self.begin_frame(&ctx, now);

        theme::paint_background(ui.painter(), ctx.viewport_rect());
        self.window_resize(&ctx);
        self.titlebar(ui, &ctx);
        self.sidebar(ui, &ctx);

        egui::CentralPanel::no_frame().show(ui, |ui| {
            egui::Frame::NONE
                .inner_margin(Margin {
                    left: 28,
                    right: 28,
                    top: 22,
                    bottom: 18,
                })
                .show(ui, |ui| match self.screen {
                    Screen::Home => self.screen_home(ui),
                    Screen::Downloads => self.screen_downloads(ui),
                    Screen::Playlist => self.screen_playlist(ui),
                    Screen::History => self.screen_history(ui),
                    Screen::Settings => self.screen_settings(ui),
                });
        });

        self.toasts(&ctx, now);
    }
}
