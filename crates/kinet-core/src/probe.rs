//! Metadata probing via `yt-dlp -J --flat-playlist`.
//!
//! Works for single videos, playlists, and channel video tabs. Playlist entries
//! come back "flat" (fast, no per-video format extraction).

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail};
use serde_json::Value;
use tokio::io::AsyncReadExt as _;
use tokio::process::Command;
use tokio::time::timeout;

use crate::paths;
use crate::process::KillOnCloseJob;
use crate::urls::{is_safe_video_id, is_youtube_url};
use crate::ytdlp::filter_extra_args;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Upper bounds so a misbehaving link or extra arguments cannot hang a probe
/// forever or make Kinet buffer unbounded metadata.
const PROBE_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_STDOUT_BYTES: u64 = 32 * 1024 * 1024;
const MAX_STDERR_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct ProbeItem {
    pub id: Option<String>,
    pub url: String,
    pub title: String,
    pub channel: Option<String>,
    pub duration: Option<f64>,
    pub thumbnail: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeKind {
    Video,
    Playlist,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProbeResult {
    pub kind: ProbeKind,
    /// The URL that was probed.
    pub url: String,
    pub id: Option<String>,
    pub title: String,
    pub channel: Option<String>,
    /// Playlist title when `kind == Playlist` (used as the folder name).
    pub playlist_title: Option<String>,
    /// For a playlist: every selectable entry. For a single video: one item.
    pub entries: Vec<ProbeItem>,
}

impl ProbeResult {
    pub fn is_playlist(&self) -> bool {
        self.kind == ProbeKind::Playlist
    }
}

pub fn probe_args(url: &str, cookies: Option<&str>, extra_args: &str) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "--ignore-config".into(),
        "-J".into(),
        "--flat-playlist".into(),
        "--no-warnings".into(),
    ];
    if let Some(browser) = cookies {
        args.push("--cookies-from-browser".into());
        args.push(browser.to_owned());
    }
    args.extend(filter_extra_args(extra_args));
    args.push("--".into());
    args.push(url.to_owned());
    args
}

/// Extract the most useful error line from yt-dlp stderr.
pub fn extract_error(stderr: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("WARNING:"))
        .collect();
    if let Some(err) = lines.iter().rev().find(|l| l.starts_with("ERROR:")) {
        return err.trim_start_matches("ERROR:").trim().to_owned();
    }
    lines
        .last()
        .map(|l| l.trim_start_matches("ERROR:").trim().to_owned())
        .unwrap_or_else(|| "yt-dlp could not read that link".to_owned())
}

/// Run `yt-dlp -J` against `url` and normalise the result.
pub async fn probe(url: &str, cookies: Option<&str>, extra_args: &str) -> Result<ProbeResult> {
    let ytdlp = paths::find_binary("yt-dlp").ok_or_else(|| anyhow!("yt-dlp is not installed yet"))?;
    probe_with(&ytdlp, url, cookies, extra_args).await
}

pub async fn probe_with(
    ytdlp: &Path,
    url: &str,
    cookies: Option<&str>,
    extra_args: &str,
) -> Result<ProbeResult> {
    if !is_youtube_url(url) {
        bail!("only YouTube links can be downloaded");
    }
    let args = probe_args(url, cookies, extra_args);
    let mut cmd = Command::new(ytdlp);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd
        .spawn()
        .with_context(|| format!("failed to start {}", ytdlp.display()))?;
    // Tie yt-dlp to Kinet's lifetime so a probe cannot linger after exit.
    let _job_guard = child.id().and_then(KillOnCloseJob::attach);
    let stdout_pipe = child
        .stdout
        .take()
        .ok_or_else(|| anyhow!("could not capture yt-dlp output"))?;
    let stderr_pipe = child
        .stderr
        .take()
        .ok_or_else(|| anyhow!("could not capture yt-dlp errors"))?;

    // Reading both pipes concurrently avoids deadlocking when stderr fills up.
    // The future is `move` so a timeout drops (and kills) the child process.
    let collect = async move {
        let mut out_reader = stdout_pipe.take(MAX_STDOUT_BYTES + 1);
        let mut err_reader = stderr_pipe.take(MAX_STDERR_BYTES + 1);
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let (out_res, err_res, status) = tokio::join!(
            out_reader.read_to_end(&mut stdout),
            err_reader.read_to_end(&mut stderr),
            child.wait(),
        );
        (out_res, err_res, status, stdout, stderr)
    };
    let (out_res, err_res, status, stdout, stderr) = match timeout(PROBE_TIMEOUT, collect).await {
        Ok(result) => result,
        Err(_) => bail!("yt-dlp took too long to read that link"),
    };
    out_res.context("read yt-dlp output")?;
    err_res.context("read yt-dlp errors")?;
    let status = status.context("wait for yt-dlp")?;
    if stdout.len() as u64 > MAX_STDOUT_BYTES {
        bail!("yt-dlp returned more metadata than Kinet accepts");
    }
    if !status.success() {
        let stderr = String::from_utf8_lossy(&stderr);
        bail!("{}", extract_error(&stderr));
    }
    let stdout = String::from_utf8_lossy(&stdout);
    parse_metadata(&stdout, url)
}

/// Parse the JSON emitted by `yt-dlp -J --flat-playlist`.
pub fn parse_metadata(json: &str, source_url: &str) -> Result<ProbeResult> {
    let v: Value = serde_json::from_str(json).context("yt-dlp returned unreadable metadata")?;
    parse_value(&v, source_url)
}

fn parse_value(v: &Value, source_url: &str) -> Result<ProbeResult> {
    let ty = v.get("_type").and_then(Value::as_str).unwrap_or("video");
    let entries_arr = v.get("entries").and_then(Value::as_array);
    let is_playlist = ty == "playlist" || ty == "multi_video" || (ty != "video" && entries_arr.is_some());

    let top_channel = v
        .get("channel")
        .or_else(|| v.get("uploader"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let top_title = v
        .get("title")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Untitled")
        .to_owned();
    let top_id = v.get("id").and_then(Value::as_str).map(str::to_owned);

    if is_playlist {
        let mut entries = Vec::new();
        if let Some(arr) = entries_arr {
            for e in arr {
                if let Some(item) = item_from_entry(e, top_channel.as_deref()) {
                    entries.push(item);
                }
            }
        }
        Ok(ProbeResult {
            kind: ProbeKind::Playlist,
            url: source_url.to_owned(),
            id: top_id,
            playlist_title: Some(top_title.clone()),
            title: top_title,
            channel: top_channel,
            entries,
        })
    } else {
        let item = item_from_entry(v, None).ok_or_else(|| anyhow!("yt-dlp returned no video information"))?;
        Ok(ProbeResult {
            kind: ProbeKind::Video,
            url: source_url.to_owned(),
            id: item.id.clone(),
            title: item.title.clone(),
            channel: item.channel.clone(),
            playlist_title: None,
            entries: vec![item],
        })
    }
}

fn item_from_entry(e: &Value, parent_channel: Option<&str>) -> Option<ProbeItem> {
    if !e.is_object() {
        return None;
    }
    let ty = e.get("_type").and_then(Value::as_str).unwrap_or("url");
    if ty == "playlist" {
        return None;
    }
    // Only interpolate an id that is URL-safe; malformed ids fall back to a
    // validated watch URL from yt-dlp instead of building an arbitrary link.
    let id = e
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| is_safe_video_id(s))
        .map(str::to_owned);
    let raw_url = e
        .get("url")
        .or_else(|| e.get("webpage_url"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|u| is_youtube_url(u));
    let url = match (&id, raw_url) {
        (Some(id), _) => format!("https://www.youtube.com/watch?v={id}"),
        (None, Some(u)) => u.to_owned(),
        _ => return None,
    };
    let title = e
        .get("title")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Untitled")
        .to_owned();
    let channel = e
        .get("channel")
        .or_else(|| e.get("uploader"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| parent_channel.map(str::to_owned));
    let duration = e
        .get("duration")
        .and_then(Value::as_f64)
        .filter(|d| d.is_finite() && *d >= 0.0);
    let thumbnail = thumbnail_of(e, id.as_deref());
    Some(ProbeItem {
        id,
        url,
        title,
        channel,
        duration,
        thumbnail,
    })
}

/// Choose a thumbnail URL for UI previews. The image decoders bundled with the
/// app only cover PNG and JPEG, while YouTube's `thumbnails` list often
/// resolves to WebP variants, so ask for the JPEG twin instead.
fn prefer_jpeg(url: &str) -> String {
    if !url.contains("ytimg.com") {
        return url.to_owned();
    }
    let (path, query) = match url.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (url, None),
    };
    if !path.ends_with(".webp") {
        return url.to_owned();
    }
    let mut out = path
        .trim_end_matches(".webp")
        .replace("/vi_webp/", "/vi/");
    out.push_str(".jpg");
    if let Some(query) = query {
        out.push('?');
        out.push_str(query);
    }
    out
}

fn thumbnail_of(e: &Value, id: Option<&str>) -> Option<String> {
    raw_thumbnail_of(e, id).map(|url| prefer_jpeg(&url))
}

fn raw_thumbnail_of(e: &Value, id: Option<&str>) -> Option<String> {
    if let Some(t) = e
        .get("thumbnail")
        .and_then(Value::as_str)
        .filter(|s| s.starts_with("https://"))
    {
        return Some(t.to_owned());
    }
    if let Some(arr) = e.get("thumbnails").and_then(Value::as_array) {
        let mut best: Option<(f64, &str)> = None;
        let mut any: Option<&str> = None;
        for t in arr {
            let Some(url) = t.get("url").and_then(Value::as_str) else {
                continue;
            };
            any.get_or_insert(url);
            let w = t.get("width").and_then(Value::as_f64).unwrap_or(0.0);
            // Prefer the largest thumbnail that is still card-sized.
            if w <= 720.0 && best.map(|(bw, _)| w >= bw).unwrap_or(true) {
                best = Some((w, url));
            }
        }
        if let Some((_, url)) = best {
            return Some(url.to_owned());
        }
        if let Some(url) = any {
            return Some(url.to_owned());
        }
    }
    // YouTube fallback thumbnail when the entry carried none.
    let id = id?;
    if id.len() == 11 {
        Some(format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"))
    } else {
        None
    }
}

/// Probe on a background thread. The outcome arrives on the returned channel
/// and `wake` is called once it is ready (for UI repainting).
pub fn spawn_probe(
    url: String,
    cookies: Option<String>,
    extra_args: String,
    wake: impl Fn() + Send + Sync + 'static,
) -> std::sync::mpsc::Receiver<Result<ProbeResult, String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("kinet-probe".into())
        .spawn(move || {
            let outcome = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt
                    .block_on(probe(&url, cookies.as_deref(), &extra_args))
                    .map_err(|err| format!("{err:#}")),
                Err(err) => Err(format!("failed to start probe runtime: {err}")),
            };
            let _ = tx.send(outcome);
            wake();
        });
    if let Err(err) = spawned {
        tracing::error!("failed to spawn probe thread: {err}");
    }
    rx
}

/// Format a duration in seconds as `m:ss` or `h:mm:ss`.
pub fn format_duration(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn extracts_error_line() {
        let err = "WARNING: something\nERROR: [youtube] abc: Video unavailable\n";
        assert_eq!(extract_error(err), "[youtube] abc: Video unavailable");
        assert_eq!(extract_error("boom"), "boom");
        assert!(!extract_error("").is_empty());
    }

    #[test]
    fn parses_single_video_json() {
        let json = r#"{
            "_type": "video",
            "id": "jNQXAC9IVRw",
            "title": "Me at the zoo",
            "channel": "jawed",
            "duration": 19.0,
            "thumbnail": "https://i.ytimg.com/vi/jNQXAC9IVRw/hqdefault.jpg",
            "formats": [{"format_id": "18"}]
        }"#;
        let r = parse_metadata(json, "https://www.youtube.com/watch?v=jNQXAC9IVRw").unwrap();
        assert_eq!(r.kind, ProbeKind::Video);
        assert!(!r.is_playlist());
        assert_eq!(r.title, "Me at the zoo");
        assert_eq!(r.entries.len(), 1);
        let e = &r.entries[0];
        assert_eq!(e.id.as_deref(), Some("jNQXAC9IVRw"));
        assert_eq!(e.url, "https://www.youtube.com/watch?v=jNQXAC9IVRw");
        assert_eq!(e.channel.as_deref(), Some("jawed"));
        assert_eq!(e.duration, Some(19.0));
        assert!(e.thumbnail.as_deref().unwrap().contains("hqdefault"));
    }

    #[test]
    fn parses_flat_playlist_json_with_gaps() {
        let json = r#"{
            "_type": "playlist",
            "id": "PL123",
            "title": "Jazz: Live / Sessions",
            "uploader": "Music",
            "entries": [
                {"_type": "url", "id": "aaaaaaaaaaa", "title": "One", "duration": 61, "channel": "A",
                 "thumbnails": [{"url": "https://t/120.jpg", "width": 120}, {"url": "https://t/480.jpg", "width": 480}, {"url": "https://t/1280.jpg", "width": 1280}]},
                null,
                {"_type": "url", "id": "bbbbbbbbbbb", "title": "Two", "duration": 125.5},
                {"_type": "playlist", "id": "nested", "title": "Nested"}
            ]
        }"#;
        let r = parse_metadata(json, "https://www.youtube.com/playlist?list=PL123").unwrap();
        assert!(r.is_playlist());
        assert_eq!(r.playlist_title.as_deref(), Some("Jazz: Live / Sessions"));
        assert_eq!(r.channel.as_deref(), Some("Music"));
        assert_eq!(r.entries.len(), 2);
        assert_eq!(r.entries[0].thumbnail.as_deref(), Some("https://t/480.jpg"));
        assert_eq!(r.entries[0].channel.as_deref(), Some("A"));
        assert_eq!(r.entries[1].channel.as_deref(), Some("Music"));
        assert_eq!(r.entries[1].duration, Some(125.5));
        // Missing thumbnails fall back to the YouTube still.
        assert_eq!(
            r.entries[1].thumbnail.as_deref(),
            Some("https://i.ytimg.com/vi/bbbbbbbbbbb/mqdefault.jpg")
        );
    }

    #[test]
    fn webp_thumbnails_are_rewritten_to_jpeg() {
        assert_eq!(
            prefer_jpeg("https://i.ytimg.com/vi_webp/dQw4w9WgXcQ/hq720.webp"),
            "https://i.ytimg.com/vi/dQw4w9WgXcQ/hq720.jpg"
        );
        assert_eq!(
            prefer_jpeg("https://i.ytimg.com/vi_webp/dQw4w9WgXcQ/sddefault.webp?sqp=abc"),
            "https://i.ytimg.com/vi/dQw4w9WgXcQ/sddefault.jpg?sqp=abc"
        );
        assert_eq!(
            prefer_jpeg("https://i.ytimg.com/vi/x/hqdefault.jpg?sqp=abc"),
            "https://i.ytimg.com/vi/x/hqdefault.jpg?sqp=abc"
        );
        assert_eq!(
            prefer_jpeg("https://example.com/a.webp"),
            "https://example.com/a.webp"
        );

        let e = json!({
            "id": "dQw4w9WgXcQ",
            "title": "T",
            "thumbnails": [
                {"url": "https://i.ytimg.com/vi_webp/dQw4w9WgXcQ/hq720.webp", "width": 1280}
            ]
        });
        let item = item_from_entry(&e, None).unwrap();
        assert_eq!(
            item.thumbnail.as_deref(),
            Some("https://i.ytimg.com/vi/dQw4w9WgXcQ/hq720.jpg")
        );
    }

    #[test]
    fn probe_args_order() {
        let args = probe_args(
            "https://youtu.be/x",
            Some("firefox"),
            "--proxy socks5://127.0.0.1:1080",
        );
        assert_eq!(
            args,
            vec![
                "--ignore-config",
                "-J",
                "--flat-playlist",
                "--no-warnings",
                "--cookies-from-browser",
                "firefox",
                "--proxy",
                "socks5://127.0.0.1:1080",
                "--",
                "https://youtu.be/x"
            ]
        );
    }

    #[test]
    fn rejects_non_youtube_urls_before_spawning() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let err = rt
            .block_on(probe_with(
                Path::new(r"C:\does-not-exist\yt-dlp.exe"),
                "https://evil.example/youtube.com/watch?v=x",
                None,
                "",
            ))
            .unwrap_err();
        assert!(err.to_string().contains("YouTube"));
    }

    #[test]
    fn drops_entries_with_untrusted_urls_and_ids() {
        let json = r#"{
            "_type": "playlist",
            "title": "Mixed",
            "entries": [
                {"_type": "url", "id": "abc\"&list=evil", "url": "https://www.youtube.com/watch?v=abc&list=evil", "title": "Odd id"},
                {"_type": "url", "id": "okid1234567", "url": "https://evil.example/x", "title": "Good id"},
                {"_type": "url", "url": "https://evil.example/x", "title": "Bad url"},
                {"_type": "url", "url": "https://youtu.be/zzzzzzzzzzz", "title": "Short link"}
            ]
        }"#;
        let r = parse_metadata(json, "https://www.youtube.com/playlist?list=PL1").unwrap();
        let urls: Vec<&str> = r.entries.iter().map(|e| e.url.as_str()).collect();
        // Unsafe id falls back to the validated watch link; foreign URLs are dropped.
        assert_eq!(r.entries.len(), 3);
        assert_eq!(urls[0], "https://www.youtube.com/watch?v=abc&list=evil");
        assert_eq!(r.entries[0].id, None);
        assert_eq!(urls[1], "https://www.youtube.com/watch?v=okid1234567");
        assert_eq!(urls[2], "https://youtu.be/zzzzzzzzzzz");
    }

    #[test]
    fn durations() {
        assert_eq!(format_duration(19.0), "0:19");
        assert_eq!(format_duration(125.5), "2:06");
        assert_eq!(format_duration(3725.0), "1:02:05");
    }
}
