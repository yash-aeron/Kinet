//! yt-dlp invocation: job specs, argument building, output-template handling
//! and progress parsing.
//!
//! Job invocations are driven entirely by machine-readable markers on stdout:
//!
//! * `kinet-progress:<downloaded>|<total>|<total_estimate>|<speed>|<eta>`
//! * `kinet-file:<absolute path>` (printed after moving / muxing finishes)
//!
//! and `ERROR:` lines on stderr.

use std::path::{Path, PathBuf};

use crate::presets::Preset;
use crate::settings::Settings;

pub const PROGRESS_PREFIX: &str = "kinet-progress:";
pub const FILE_PREFIX: &str = "kinet-file:";

/// Options snapshotted from settings when a job is queued.
#[derive(Clone, Debug, PartialEq)]
pub struct JobOptions {
    pub embed_subs: bool,
    pub subtitle_langs: String,
    pub embed_thumbnail: bool,
    pub embed_metadata: bool,
    pub sponsorblock: bool,
    pub cookies_browser: Option<String>,
}

impl JobOptions {
    pub fn from_settings(s: &Settings) -> Self {
        Self {
            embed_subs: s.embed_subs,
            subtitle_langs: s.subtitle_langs.clone(),
            embed_thumbnail: s.embed_thumbnail,
            embed_metadata: s.embed_metadata,
            sponsorblock: s.sponsorblock,
            cookies_browser: s.cookies_browser.ytdlp_key().map(str::to_owned),
        }
    }
}

/// Everything needed to download one video.
#[derive(Clone, Debug, PartialEq)]
pub struct JobSpec {
    pub url: String,
    pub video_id: Option<String>,
    pub title: String,
    pub channel: Option<String>,
    /// Playlist name; when set, `{playlist}` in the template resolves to a
    /// folder with this name under the download root.
    pub playlist: Option<String>,
    /// 1-based position inside the playlist, if any.
    pub index: Option<usize>,
    pub duration: Option<f64>,
    pub thumbnail: Option<String>,
    pub preset: Preset,
    pub custom_format: String,
    pub extra_args: String,
    pub output_root: PathBuf,
    pub template: String,
    pub options: JobOptions,
}

/// Split a command-line string into arguments, honouring single and double
/// quotes. Backslashes are literal (Windows paths) except for `\"` and `\\`
/// inside double quotes.
pub fn split_args(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut has = false;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                } else if c == '\\' && q == '"' && matches!(chars.peek(), Some('"') | Some('\\')) {
                    if let Some(next) = chars.next() {
                        cur.push(next);
                    }
                } else {
                    cur.push(c);
                }
            }
            None => match c {
                '"' | '\'' => {
                    quote = Some(c);
                    has = true;
                }
                c if c.is_whitespace() => {
                    if has {
                        args.push(std::mem::take(&mut cur));
                        has = false;
                    }
                }
                other => {
                    cur.push(other);
                    has = true;
                }
            },
        }
    }
    if has {
        args.push(cur);
    }
    args
}

/// Long yt-dlp options that must never be accepted from the user-supplied
/// extra-arguments field. Each entry is `(name, takes_value)`. They can run
/// arbitrary programs, load executable plugins/config, or redirect output
/// outside Kinet's download root.
const DENIED_LONG_OPTIONS: &[(&str, bool)] = &[
    ("--exec", true),
    ("--exec-before-download", true),
    ("--netrc-cmd", true),
    ("--downloader", true),
    ("--external-downloader", true),
    ("--ffmpeg-location", true),
    ("--config-location", true),
    ("--plugin-dirs", true),
    ("--paths", true),
    ("--output", true),
];

/// Short yt-dlp options in the same category: `-o/--output` and `-P/--paths`.
const DENIED_SHORT_OPTIONS: &[char] = &['o', 'P'];

/// Returns `Some(takes_value)` when `arg` is a denied option. Handles exact
/// flags, `--flag=value` forms and glued short forms such as `-oC:\out`.
fn denied_option(arg: &str) -> Option<bool> {
    if let Some(rest) = arg.strip_prefix("--") {
        let name = rest.split('=').next().unwrap_or(rest);
        return DENIED_LONG_OPTIONS
            .iter()
            .find(|(flag, _)| flag.trim_start_matches("--") == name)
            .map(|(_, takes)| *takes);
    }
    if let Some(rest) = arg.strip_prefix('-') {
        let mut chars = rest.chars();
        let first = chars.next()?;
        if DENIED_SHORT_OPTIONS.contains(&first) {
            // `-o PATH` consumes the next argument; `-oPATH` is self-contained.
            return Some(rest.chars().count() == 1);
        }
    }
    None
}

/// Split user extra arguments and drop options that could execute code or
/// write outside the download folder. Values belonging to a dropped option
/// are removed with it so they cannot be reinterpreted as positional URLs.
pub fn filter_extra_args(input: &str) -> Vec<String> {
    let args = split_args(input);
    let mut out: Vec<String> = Vec::with_capacity(args.len());
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        i += 1;
        if let Some(takes_value) = denied_option(arg) {
            tracing::warn!(argument = %arg, "ignoring unsafe yt-dlp extra argument");
            if takes_value && !arg.contains('=') {
                i += 1;
            }
            continue;
        }
        out.push(arg.clone());
    }
    out
}

/// Make a string safe to use as a single Windows folder / file name.
pub fn sanitize_filename(name: &str) -> String {
    const BAD: &[char] = &['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    let mut out = String::with_capacity(name.len());
    let mut last_space = false;
    for ch in name.chars() {
        let c = if ch.is_control() || BAD.contains(&ch) { ' ' } else { ch };
        if c.is_whitespace() {
            if !last_space && !out.is_empty() {
                out.push(' ');
            }
            last_space = true;
        } else {
            out.push(c);
            last_space = false;
        }
    }
    let mut out: String = out.chars().take(120).collect();
    out = out.trim().trim_end_matches(['.', ' ']).to_owned();
    if out.is_empty() {
        return "playlist".to_owned();
    }
    let stem = out.split('.').next().unwrap_or("").to_ascii_uppercase();
    let bytes = stem.as_bytes();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (bytes.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && bytes[3].is_ascii_digit()
            && bytes[3] != b'0');
    if reserved {
        out.insert(0, '_');
    }
    out
}

/// Convert Kinet's filename template into a yt-dlp output template relative to
/// the download root. `playlist` is `Some(name)` for playlist items and `None`
/// for single videos (the `{playlist}` segment is dropped in that case).
pub fn build_output_template(template: &str, playlist: Option<&str>, index: Option<usize>) -> String {
    let mut template = template.trim().to_owned();
    if template.is_empty() {
        template = "{playlist}/{title} [{id}].{ext}".to_owned();
    }
    let norm = template.replace('\\', "/");
    let mut segments: Vec<String> = Vec::new();
    for seg in norm.split('/') {
        let seg = seg.trim();
        // Relative-only template: no `.` / `..` traversal and no drive prefixes.
        if seg.is_empty() || seg == "." || seg == ".." {
            continue;
        }
        if seg == "{playlist}" {
            // Playlist folders are created only for playlist items.
            if let Some(name) = playlist {
                segments.push(sanitize_filename(name));
            }
            continue;
        }
        let seg = seg.replace(':', "");
        let seg = seg.trim();
        if seg.is_empty() {
            continue;
        }
        segments.push(seg.to_owned());
    }
    if segments.is_empty() {
        segments.push("%(title)s [%(id)s].%(ext)s".to_owned());
    }
    let mut out = segments.join("/");
    out = out.replace("{title}", "%(title)s");

    out = out.replace("{id}", "%(id)s");
    out = out.replace("{channel}", "%(channel,uploader|Unknown)s");
    out = out.replace("{ext}", "%(ext)s");
    let index_str = index.map(|i| format!("{i:03}")).unwrap_or_else(|| "1".to_owned());
    out = out.replace("{index}", &index_str);
    if let Some(name) = playlist {
        out = out.replace("{playlist}", &sanitize_filename(name));
    } else {
        out = out.replace("{playlist}", "");
    }
    if !out.contains("%(ext)s") {
        out.push_str(".%(ext)s");
    }
    out
}

/// Build the full yt-dlp argument list (without the program name).
///
/// `temp_dir` is where yt-dlp stages every intermediate file; only the final
/// media file is moved into `spec.output_root`, so canceling a job can simply
/// delete the scratch folder.
pub fn build_args(
    spec: &JobSpec,
    ffmpeg_dir: Option<&Path>,
    resume: bool,
    temp_dir: Option<&Path>,
) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    let mut push = |items: &[&str]| {
        for i in items {
            args.push((*i).to_owned());
        }
    };

    push(&[
        "--newline",
        "--progress",
        "--no-simulate",
        "--windows-filenames",
        "--no-playlist",
    ]);
    if resume {
        push(&["--continue"]);
    }
    push(&["--print", "after_move:kinet-file:%(filepath)s"]);
    push(&[
        "--progress-template",
        "download:kinet-progress:%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s",
    ]);
    if let Some(dir) = ffmpeg_dir {
        args.push("--ffmpeg-location".to_owned());
        args.push(dir.to_string_lossy().into_owned());
    }

    // Format selection.
    let custom = spec.custom_format.trim();
    if spec.preset == Preset::Custom {
        if custom.is_empty() {
            // Empty custom selector: behave like the Best preset.
            args.extend(Preset::Best.ytdlp_args());
        } else {
            args.push("-f".to_owned());
            args.push(custom.to_owned());
        }
    } else {
        args.extend(spec.preset.ytdlp_args());
    }

    // Post-processing.
    if spec.options.embed_subs && !spec.preset.is_audio() {
        args.push("--embed-subs".to_owned());
        let langs = spec.options.subtitle_langs.trim();
        if !langs.is_empty() {
            args.push("--sub-langs".to_owned());
            args.push(langs.to_owned());
        }
    }
    if spec.options.embed_metadata {
        args.push("--embed-metadata".to_owned());
    }
    if spec.options.embed_thumbnail {
        args.push("--embed-thumbnail".to_owned());
    }
    if spec.options.sponsorblock {
        args.push("--sponsorblock-mark".to_owned());
        args.push("all".to_owned());
    }
    if let Some(browser) = &spec.options.cookies_browser {
        args.push("--cookies-from-browser".to_owned());
        args.push(browser.clone());
    }

    // Destination: final files under `home`, everything in flight under `temp`.
    args.push("-P".to_owned());
    args.push(format!("home:{}", spec.output_root.to_string_lossy()));
    if let Some(dir) = temp_dir {
        args.push("-P".to_owned());
        args.push(format!("temp:{}", dir.to_string_lossy()));
    }
    args.push("-o".to_owned());
    args.push(build_output_template(
        &spec.template,
        spec.playlist.as_deref(),
        spec.index,
    ));

    // User extras come last so they can override preset behaviour. Options
    // that can execute programs or escape the download root are filtered out.
    args.extend(filter_extra_args(&spec.extra_args));

    // The URL is always the final positional argument, after `--`, so even a
    // malformed value can never be interpreted as a yt-dlp option.
    args.push("--".to_owned());
    args.push(spec.url.clone());
    args
}

/// One progress sample parsed from a `kinet-progress:` line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProgressUpdate {
    pub downloaded: u64,
    pub total: Option<u64>,
    pub speed: Option<f64>,
    pub eta: Option<u64>,
}

fn parse_num(s: &str) -> Option<f64> {
    let s = s.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("NA") || s.eq_ignore_ascii_case("none") {
        return None;
    }
    s.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Parse a `kinet-progress:` line. Returns `None` for anything else.
pub fn parse_progress(line: &str) -> Option<ProgressUpdate> {
    let rest = line.trim().strip_prefix(PROGRESS_PREFIX)?;
    let parts: Vec<&str> = rest.split('|').collect();
    if parts.len() < 5 {
        return None;
    }
    let downloaded = parse_num(parts[0]).unwrap_or(0.0).max(0.0) as u64;
    let total = parse_num(parts[1])
        .filter(|v| *v > 0.0)
        .or_else(|| parse_num(parts[2]).filter(|v| *v > 0.0))
        .map(|v| v as u64);
    let speed = parse_num(parts[3]).filter(|v| *v > 0.0);
    let eta = parse_num(parts[4]).filter(|v| *v >= 0.0).map(|v| v as u64);
    Some(ProgressUpdate {
        downloaded,
        total,
        speed,
        eta,
    })
}

/// Fetch the final path from a `kinet-file:` line.
pub fn parse_file_line(line: &str) -> Option<&str> {
    let rest = line.trim().strip_prefix(FILE_PREFIX)?.trim();
    (!rest.is_empty()).then_some(rest)
}

// ------------------------------------------------------------------ format ---

/// Human-readable byte count: `932 B`, `4.2 MB`, `1.31 GB`.
pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

/// `1.8 MB/s`.
pub fn format_speed(bytes_per_sec: f64) -> String {
    if !bytes_per_sec.is_finite() || bytes_per_sec <= 0.0 {
        return "—".to_owned();
    }
    format!("{}/s", format_bytes(bytes_per_sec.round() as u64))
}

/// `0:42`, `12:05`, `1:02:03`.
pub fn format_eta(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, (seconds % 3600) / 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_args_handles_quotes_and_windows_paths() {
        assert_eq!(
            split_args(r#"--proxy socks5://127.0.0.1:1080 --limit-rate 2M"#),
            vec!["--proxy", "socks5://127.0.0.1:1080", "--limit-rate", "2M"]
        );
        assert_eq!(
            split_args(r#"--cookies "C:\My Files\cookies.txt" -f '137+140'"#),
            vec!["--cookies", r"C:\My Files\cookies.txt", "-f", "137+140"]
        );
        assert_eq!(split_args(r#"--user-agent "Kinet \"quoted\"""#), vec!["--user-agent", r#"Kinet "quoted""#]);
        assert!(split_args("   ").is_empty());
    }

    #[test]
    fn sanitize_removes_illegal_and_trailing_chars() {
        assert_eq!(sanitize_filename("My: Playlist? <2024>  "), "My Playlist 2024");
        assert_eq!(sanitize_filename("  ...  "), "playlist");
        assert_eq!(sanitize_filename("CON"), "_CON");
        assert_eq!(sanitize_filename("com1"), "_com1");
        assert_eq!(sanitize_filename("a/b\\c"), "a b c");
        assert!(sanitize_filename(&"x".repeat(300)).chars().count() <= 120);
    }

    #[test]
    fn output_template_drops_playlist_segment_for_singles() {
        let tpl = "{playlist}/{title} [{id}].{ext}";
        assert_eq!(
            build_output_template(tpl, None, None),
            "%(title)s [%(id)s].%(ext)s"
        );
        assert_eq!(
            build_output_template(tpl, Some("Jazz: Live"), Some(7)),
            "Jazz Live/%(title)s [%(id)s].%(ext)s"
        );
    }

    #[test]
    fn output_template_replaces_all_placeholders() {
        let out = build_output_template(
            "{playlist}/{index} - {title} ({channel}) [{id}].{ext}",
            Some("PL"),
            Some(3),
        );
        assert_eq!(
            out,
            "PL/003 - %(title)s (%(channel,uploader|Unknown)s) [%(id)s].%(ext)s"
        );
        let no_ext = build_output_template("{title} [{id}]", None, None);
        assert_eq!(no_ext, "%(title)s [%(id)s].%(ext)s");
    }

    #[test]
    fn progress_parser_reads_samples() {
        let p = parse_progress("kinet-progress:130048|223779|NA|1187452.04|0").unwrap();
        assert_eq!(p.downloaded, 130048);
        assert_eq!(p.total, Some(223779));
        assert!(p.speed.unwrap() > 1_000_000.0);
        assert_eq!(p.eta, Some(0));

        let est = parse_progress("kinet-progress:1024|NA|309288|NA|NA").unwrap();
        assert_eq!(est.total, Some(309288));
        assert_eq!(est.speed, None);
        assert_eq!(est.eta, None);
        assert!(parse_progress("other").is_none());
    }

    #[test]
    fn file_line_parser() {
        assert_eq!(
            parse_file_line(r"kinet-file:C:\Users\me\Downloads\Kinet\Video [x].mp4"),
            Some(r"C:\Users\me\Downloads\Kinet\Video [x].mp4")
        );
        assert_eq!(parse_file_line("kinet-file:"), None);
    }

    fn spec(preset: Preset) -> JobSpec {
        JobSpec {
            url: "https://www.youtube.com/watch?v=abc".into(),
            video_id: Some("abc".into()),
            title: "T".into(),
            channel: Some("C".into()),
            playlist: Some("My List".into()),
            index: Some(2),
            duration: Some(10.0),
            thumbnail: None,
            preset,
            custom_format: "137+140".into(),
            extra_args: "--limit-rate 2M".into(),
            output_root: PathBuf::from(r"C:\Downloads"),
            template: "{playlist}/{title} [{id}].{ext}".into(),
            options: JobOptions {
                embed_subs: true,
                subtitle_langs: "en.*,en".into(),
                embed_thumbnail: true,
                embed_metadata: true,
                sponsorblock: true,
                cookies_browser: Some("firefox".into()),
            },
        }
    }

    #[test]
    fn build_args_contains_expected_flags() {
        let tmp = Path::new(r"C:\Scratch\job-1");
        let args = build_args(
            &spec(Preset::P1080),
            Some(Path::new(r"C:\bin")),
            false,
            Some(tmp),
        );
        let joined = args.join(" ");
        assert!(joined.contains("-f bv*[height<=1080]+ba/b[height<=1080]/b"));
        assert!(joined.contains("-S res,ext:mp4:m4a"));
        assert!(joined.contains("--print after_move:kinet-file:%(filepath)s"));
        assert!(joined.contains("--embed-subs --sub-langs en.*,en"));
        assert!(joined.contains("--embed-metadata"));
        assert!(joined.contains("--embed-thumbnail"));
        assert!(joined.contains("--sponsorblock-mark all"));
        assert!(joined.contains("--cookies-from-browser firefox"));
        assert!(joined.contains(r#"--ffmpeg-location C:\bin"#));
        assert!(joined.contains(r#"-P home:C:\Downloads -P temp:C:\Scratch\job-1 -o My List/%(title)s [%(id)s].%(ext)s"#));
        assert!(joined.ends_with("--limit-rate 2M -- https://www.youtube.com/watch?v=abc"));
        assert!(!joined.contains("--continue"));
        assert!(
            build_args(&spec(Preset::P1080), None, true, None)
                .join(" ")
                .contains("--continue")
        );
    }

    #[test]
    fn audio_presets_skip_subtitles_and_custom_format_applies() {
        let audio = build_args(&spec(Preset::Mp3_320), None, false, None).join(" ");
        assert!(audio.contains("-x --audio-format mp3 --audio-quality 320K"));
        assert!(!audio.contains("--embed-subs"));
        let custom = build_args(&spec(Preset::Custom), None, false, None).join(" ");
        assert!(custom.contains("-f 137+140"));
        let empty_custom = {
            let mut s = spec(Preset::Custom);
            s.custom_format = "  ".into();
            build_args(&s, None, false, None).join(" ")
        };
        assert!(empty_custom.contains("--format-sort res,ext:mp4:m4a"));
        assert!(!empty_custom.contains(" -f "));
    }

    #[test]
    fn output_template_cannot_escape_download_root() {
        assert_eq!(
            build_output_template("../../outside/{title}.{ext}", None, None),
            "outside/%(title)s.%(ext)s"
        );
        assert_eq!(
            build_output_template("C:/Windows/System32/{title}.{ext}", None, None),
            "C/Windows/System32/%(title)s.%(ext)s"
        );
        assert_eq!(
            build_output_template("./{title}.{ext}", None, None),
            "%(title)s.%(ext)s"
        );
        // A template made only of traversal segments falls back to the default.
        assert_eq!(
            build_output_template("../..", None, None),
            "%(title)s [%(id)s].%(ext)s"
        );
    }

    #[test]
    fn extra_args_drop_code_execution_and_output_overrides() {
        let kept = filter_extra_args(
            "--proxy socks5://127.0.0.1:1080 --limit-rate 2M --downloader curl --exec calc --output=x.mp4 -o y.mp4 -P C:\\tmp --paths C:\\p --ffmpeg-location C:\\evil\\ffmpeg.exe --config-location C:\\evil.conf --plugin-dirs C:\\plugins --netrc-cmd calc --exec=whoami -oC:\\glued.mp4 -PC:\\glued",
        );
        assert_eq!(
            kept,
            vec![
                "--proxy",
                "socks5://127.0.0.1:1080",
                "--limit-rate",
                "2M",
            ]
        );
        // The dropped options' values must not leak into the final arguments.
        let spec_args = {
            let mut s = spec(Preset::Best);
            s.extra_args = "--exec \"calc.exe\" --limit-rate 1M".into();
            build_args(&s, None, false, None)
        };
        assert!(!spec_args.iter().any(|a| a == "calc.exe"));
        assert!(spec_args.iter().any(|a| a == "--limit-rate"));
        assert_eq!(
            &spec_args[spec_args.len() - 2..],
            &[
                "--".to_owned(),
                "https://www.youtube.com/watch?v=abc".to_owned()
            ]
        );
    }

    #[test]
    fn formatting_helpers() {
        assert_eq!(format_bytes(932), "932 B");
        assert_eq!(format_bytes(4_404_019), "4.2 MB");
        assert_eq!(format_eta(0), "0:00");
        assert_eq!(format_eta(65), "1:05");
        assert_eq!(format_eta(3723), "1:02:03");
        assert_eq!(format_speed(1_500_000.0), "1.4 MB/s");
        assert_eq!(format_speed(0.0), "—");
    }
}
