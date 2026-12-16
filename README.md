# Kinet

A fast, minimal YouTube downloader for Windows, built in Rust (egui) on top of yt-dlp and FFmpeg.

- Paste a video or playlist link; pick a quality preset
- Playlist browser with per-video selection and thumbnails
- Parallel queue with pause, resume, cancel and retry
- Local download history (search, open folder, copy path, re-download)
- yt-dlp and FFmpeg are fetched automatically on first launch into `%APPDATA%\Kinet\bin`

## Build

    cargo run            # debug
    cargo build --release
    cargo test --workspace

Layout: `crates/kinet-core` (headless engine) and `crates/kinet-app` (GUI).

License: MIT
