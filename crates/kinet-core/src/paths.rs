//! Filesystem locations used by Kinet. Windows only by design.
//!
//! Everything lives under `%APPDATA%\Kinet`:
//! - `settings.json`
//! - `kinet.db` (download history)
//! - `bin\` (auto-provisioned `yt-dlp.exe`, `ffmpeg.exe`, `ffprobe.exe`)
//! - `cookies.txt` (optional Netscape cookie jar exported by the app)

use std::path::{Path, PathBuf};

/// `%APPDATA%\Kinet` — created on demand.
pub fn app_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("Kinet"));
    let dir = base.join("Kinet");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn bin_dir() -> PathBuf {
    let dir = app_dir().join("bin");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn settings_path() -> PathBuf {
    app_dir().join("settings.json")
}

pub fn history_db_path() -> PathBuf {
    app_dir().join("kinet.db")
}

pub fn cookies_path() -> PathBuf {
    app_dir().join("cookies.txt")
}

/// Scratch directory for in-flight downloads. yt-dlp writes `.part` files,
/// fragments, thumbnails and intermediate streams here, then moves only the
/// finished file into the download folder.
pub fn jobs_temp_root() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("Kinet").join("tmp").join("jobs")
}

/// Default download folder: `%USERPROFILE%\Downloads\Kinet`.
pub fn default_download_root() -> PathBuf {
    let base = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Downloads").join("Kinet")
}

/// Where the app looks for a binary: the managed `bin` folder first, then
/// whatever is on `PATH`.
pub fn find_binary(name: &str) -> Option<PathBuf> {
    let exe = format!("{name}.exe");
    let managed = bin_dir().join(&exe);
    if managed.is_file() {
        return Some(managed);
    }
    // PATH lookup without spawning a process.
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(&exe);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Reveal a file in Explorer (`explorer /select,<path>`), falling back to
/// opening its parent folder.
pub fn reveal_in_explorer(path: &Path) -> std::io::Result<()> {
    use std::process::Command;
    if path.exists() {
        Command::new("explorer").arg(format!("/select,{}", path.display())).spawn()?;
    } else if let Some(parent) = path.parent() {
        Command::new("explorer").arg(parent).spawn()?;
    }
    Ok(())
}

/// Open a path with the default shell handler.
pub fn open_path(path: &Path) -> std::io::Result<()> {
    use std::process::Command;
    Command::new("cmd").args(["/C", "start", "", &path.to_string_lossy()]).spawn()?;
    Ok(())
}
