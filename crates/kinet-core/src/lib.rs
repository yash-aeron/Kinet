//! Core (headless) engine for Kinet: settings, binary provisioning, yt-dlp
//! orchestration, the download queue and history. No GUI dependencies.

pub mod binaries;
pub mod history;
pub mod paths;
pub mod presets;
pub mod probe;
pub mod process;
pub mod queue;
pub mod settings;
pub mod urls;
pub mod ytdlp;
