<div align="center">

# Kinet

**A fast, minimal YouTube downloader for Windows.**
Native Rust GUI powered by [yt-dlp](https://github.com/yt-dlp/yt-dlp) and [FFmpeg](https://ffmpeg.org/).

[![CI](https://github.com/yash-aeron/Kinet/actions/workflows/ci.yml/badge.svg)](https://github.com/yash-aeron/Kinet/actions/workflows/ci.yml)
![Platform](https://img.shields.io/badge/platform-Windows-blue)
![Rust](https://img.shields.io/badge/rust-2024-orange)
[![License: MIT](https://img.shields.io/badge/license-MIT-green)](#license)

</div>

![Kinet home screen](assets/screenshot-home.png)

## Features

- **Paste and go.** Drop in a video, playlist or channel link; Kinet reads it and queues the download.
- **Quality presets.** Best, 2160p, 1440p, 1080p, 720p, MP3 320k/192k, M4A, or a custom yt-dlp format string.
- **Playlist browser.** Thumbnails, durations and per-video selection before anything is queued.
- **Parallel queue.** Configurable concurrency (1-8) with pause, resume, cancel and retry. Canceling cleans up partial files.
- **Local history.** Searchable SQLite history with open-folder, copy-path, re-download and delete actions.
- **Zero setup.** yt-dlp and FFmpeg are downloaded automatically on first launch into `%APPDATA%\Kinet\bin`, and only installed after their SHA-256 digest is verified.
- **Power options.** Embed subtitles, thumbnail and metadata; SponsorBlock; browser cookies for age-restricted content; custom filename templates and extra yt-dlp arguments.
- **Clipboard watch.** Optionally detects copied YouTube links.

## Security

- **Verified engine binaries.** yt-dlp and FFmpeg are fetched over HTTPS from GitHub releases and are only installed when the download matches the published SHA-256 digest. Provisioning fails closed if no digest is available, and downloads are size-capped.
- **Strict link validation.** Only `https://` links on YouTube-owned hosts are accepted, both in the UI and again inside the core right before yt-dlp is started. Playlist entries and re-downloads from history go through the same check.
- **No shell launching.** Opening folders uses `ShellExecuteW` and revealing files passes a single quoted argument to Explorer, so download titles or folder names containing `&`, `|`, `%` or similar characters cannot inject commands.
- **Constrained yt-dlp arguments.** URLs are passed after `--`, filename templates are kept relative to the download folder, and extra arguments that could execute programs or write outside the download root (`--exec`, `--downloader`, `--ffmpeg-location`, `--config-location`, `--plugin-dirs`, `-o/--output`, `-P/--paths`, and related flags) are ignored.
- **Bounded probing.** Metadata probes time out and cap how much output they accept, and ignore relative `PATH` entries when locating tools.
- **No orphaned downloads.** Child processes are placed in a Windows Job Object with kill-on-close, so closing or crashing Kinet stops every yt-dlp/FFmpeg process it started. Scratch files live under `%LOCALAPPDATA%\Kinet\tmp` and are cleared on the next launch.
- **Hardened CI.** GitHub Actions are pinned to commit SHAs with read-only repository permissions.

## Getting started

### Requirements

- Windows 10 or later
- [Rust](https://rustup.rs/) (stable) to build from source
- Internet access on first launch (to fetch yt-dlp and FFmpeg)

### Build and run

```powershell
git clone https://github.com/yash-aeron/Kinet.git
cd Kinet
cargo run --release
```

Run the tests with `cargo test --workspace`. A release binary is also produced by CI as the `kinet-windows` artifact.

## Usage

1. Paste a YouTube link on **Home** and press Enter.
2. Single videos are queued immediately. For playlists, choose the videos on the **Playlist** screen and click **Download**.
3. Follow progress on **Downloads**. Finished files go to `%USERPROFILE%\Downloads\Kinet` by default.
4. Revisit past downloads in **History**.

Settings (download folder, filename template, concurrency, cookies, post-processing) are stored in `%APPDATA%\Kinet\settings.json`; history lives in `%APPDATA%\Kinet\kinet.db`.

## Project structure

| Path | Purpose |
| --- | --- |
| `crates/kinet-core` | Headless engine: settings, binary provisioning, yt-dlp orchestration, queue, history |
| `crates/kinet-app` | egui/eframe GUI: screens, theme, widgets |
| `assets/fonts` | Bundled Inter and JetBrains Mono fonts (see their license files) |
| `assets/screenshot-home.png` | Screenshot used in this README |

## Disclaimer

Kinet is a front end for yt-dlp. Only download content you have the right to download, and respect YouTube's Terms of Service and applicable copyright law.

## License

Released under the MIT License. Bundled fonts are under their own licenses (SIL OFL 1.1) in `assets/fonts`.
