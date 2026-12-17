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
    // PATH lookup without spawning a process. Relative or empty PATH entries
    // are ignored so a binary dropped in the working directory can never be
    // picked up by accident.
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        if dir.as_os_str().is_empty() || !dir.is_absolute() {
            continue;
        }
        let candidate = dir.join(&exe);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn explorer_path(path: &Path) -> std::io::Result<String> {
    let text = path.to_string_lossy().into_owned();
    if text.contains('"') || text.chars().any(char::is_control) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "path contains characters Explorer cannot be given safely",
        ));
    }
    Ok(text)
}

/// Reveal a file in Explorer (`explorer /select,"<path>"`), falling back to
/// opening its parent folder.
///
/// `raw_arg` is used so the path is wrapped in a single quoted argument;
/// Explorer expects the `/select,<path>` form without a separating space.
/// The path is validated to contain no quotes or control characters first, so
/// a crafted download title cannot inject extra Explorer arguments.
pub fn reveal_in_explorer(path: &Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    let text = explorer_path(path)?;
    if path.exists() && !text.ends_with('\\') {
        Command::new("explorer")
            .raw_arg(format!("/select,\"{text}\""))
            .spawn()?;
    } else if path.is_dir() {
        Command::new("explorer").arg(path).spawn()?;
    } else if let Some(parent) = path.parent() {
        let parent_text = explorer_path(parent)?;
        Command::new("explorer")
            .raw_arg(format!("\"{parent_text}\""))
            .spawn()?;
    }
    Ok(())
}

/// Open a path with the default shell handler via `ShellExecuteW`.
///
/// This deliberately avoids `cmd /C start`, which re-parses the path as a
/// command line and would let characters such as `&`, `|` or `%` in a
/// download folder name run commands or expand environment variables.
pub fn open_path(path: &Path) -> std::io::Result<()> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt as _;
    use std::ptr;

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: *mut c_void,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            show_cmd: i32,
        ) -> *mut c_void;
    }

    const SW_SHOWNORMAL: i32 = 1;
    let verb: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
    let file: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: both buffers are NUL-terminated and live for the duration of the
    // call; the remaining pointer arguments are NULL as documented.
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if result as isize <= 32 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::Other,
            format!("ShellExecuteW failed (code {})", result as isize),
        ));
    }
    Ok(())
}
