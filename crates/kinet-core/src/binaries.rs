//! Engine binary provisioning.
//!
//! On first run Kinet downloads its own copy of `yt-dlp.exe` (and an FFmpeg
//! build when FFmpeg is not already available) into `%APPDATA%\Kinet\bin`.
//! Every download is verified against the SHA-256 digest published by the
//! upstream GitHub release before it is moved into place.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow, bail};
use futures_util::StreamExt as _;
use serde::Deserialize;
use sha2::{Digest as _, Sha256};
use tokio::sync::mpsc::UnboundedSender;

use crate::paths;

const USER_AGENT: &str = concat!("Kinet/", env!("CARGO_PKG_VERSION"));
const YTDLP_RELEASE_API: &str = "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest";
const FFMPEG_RELEASE_API: &str = "https://api.github.com/repos/BtbN/FFmpeg-Builds/releases/latest";
const FFMPEG_ASSET: &str = "ffmpeg-master-latest-win64-gpl.zip";
/// Sanity cap for engine downloads; prevents a bad response from filling the
/// disk. FFmpeg archives are well under this and yt-dlp is a few dozen MB.
const MAX_ASSET_BYTES: u64 = 512 * 1024 * 1024;

/// Progress events emitted while provisioning runs.
#[derive(Clone, Debug)]
pub enum ProvisionEvent {
    Started {
        tool: &'static str,
        total: Option<u64>,
    },
    Progress {
        tool: &'static str,
        downloaded: u64,
        total: Option<u64>,
    },
    Verifying {
        tool: &'static str,
    },
    Installed {
        tool: &'static str,
        path: PathBuf,
    },
    Failed {
        tool: &'static str,
        error: String,
    },
    Finished {
        yt_dlp_ok: bool,
        ffmpeg_ok: bool,
    },
}

/// Which engine tools are currently resolvable.
#[derive(Clone, Debug, Default)]
pub struct EngineStatus {
    pub yt_dlp: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
}

impl EngineStatus {
    pub fn detect() -> Self {
        Self {
            yt_dlp: paths::find_binary("yt-dlp"),
            ffmpeg: paths::find_binary("ffmpeg"),
        }
    }

    pub fn ready(&self) -> bool {
        self.yt_dlp.is_some() && self.ffmpeg.is_some()
    }

    pub fn missing(&self) -> bool {
        self.yt_dlp.is_none() || self.ffmpeg.is_none()
    }
}

#[derive(Debug, Deserialize)]
struct Release {
    #[allow(dead_code)]
    tag_name: Option<String>,
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: Option<u64>,
    digest: Option<String>,
}

/// Format bytes as lowercase hex.
pub fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(s, "{b:02x}");
    }
    s
}

/// Parse a GitHub asset digest (`sha256:<hex>`) into a bare lowercase hex hash.
fn parse_digest(digest: &str) -> Option<String> {
    let hex = digest.strip_prefix("sha256:")?.trim().to_ascii_lowercase();
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then_some(hex)
}

/// Only GitHub-hosted release assets over HTTPS are accepted as download
/// sources. The URLs come from a TLS-verified GitHub API response, so this is
/// defence in depth against a compromised or spoofed API body.
fn is_trusted_download_url(raw: &str) -> bool {
    let Ok(url) = url::Url::parse(raw) else {
        return false;
    };
    if url.scheme() != "https" || url.port().is_some_and(|p| p != 443) {
        return false;
    }
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    host == "github.com" || host == "objects.githubusercontent.com"
}

fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        // Never follow a redirect down to plain HTTP.
        .https_only(true)
        .redirect(reqwest::redirect::Policy::limited(5))
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(Duration::from_secs(120))
        .build()
        .context("build HTTP client")
}

async fn fetch_release(client: &reqwest::Client, api: &str) -> Result<Release> {
    let resp = client
        .get(api)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .with_context(|| format!("request {api}"))?;
    if !resp.status().is_success() {
        bail!("GitHub API returned HTTP {}", resp.status());
    }
    let body = resp.bytes().await.context("read release metadata")?;
    serde_json::from_slice::<Release>(&body).context("parse release metadata")
}

/// Digest for `yt-dlp.exe`: prefer the asset digest, fall back to SHA2-256SUMS.
async fn ytdlp_checksum(client: &reqwest::Client, release: &Release) -> Option<String> {
    if let Some(asset) = release.assets.iter().find(|a| a.name == "yt-dlp.exe") {
        if let Some(hex) = asset.digest.as_deref().and_then(parse_digest) {
            return Some(hex);
        }
    }
    let sums = release.assets.iter().find(|a| a.name == "SHA2-256SUMS")?;
    if !is_trusted_download_url(&sums.browser_download_url) {
        tracing::warn!("ignoring SHA2-256SUMS asset hosted outside GitHub");
        return None;
    }
    let text = client
        .get(&sums.browser_download_url)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .text()
        .await
        .ok()?;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let (hash, name) = (parts.next()?, parts.next()?);
        if name.trim_start_matches('*') == "yt-dlp.exe" {
            let hash = hash.to_ascii_lowercase();
            if hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Some(hash);
            }
        }
    }
    None
}

async fn download_to_file(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    tool: &'static str,
    total_hint: Option<u64>,
    tx: &UnboundedSender<ProvisionEvent>,
) -> Result<String> {
    if !is_trusted_download_url(url) {
        bail!("refusing to download {tool} from an untrusted URL");
    }
    let resp = client
        .get(url)
        .send()
        .await
        .with_context(|| format!("request {url}"))?;
    if !resp.status().is_success() {
        bail!("download failed with HTTP {}", resp.status());
    }
    let total = resp.content_length().or(total_hint);
    if total.is_some_and(|t| t > MAX_ASSET_BYTES) {
        bail!("{tool} download is larger than Kinet allows");
    }
    let mut file = File::create(dest).with_context(|| format!("create {}", dest.display()))?;
    let _ = tx.send(ProvisionEvent::Started { tool, total });

    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut last_emit = Instant::now();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.context("read download stream")?;
        downloaded += chunk.len() as u64;
        if downloaded > MAX_ASSET_BYTES {
            bail!("{tool} download exceeded the size limit");
        }
        file.write_all(&chunk).context("write download")?;
        hasher.update(&chunk);
        if last_emit.elapsed() >= Duration::from_millis(120) {
            last_emit = Instant::now();
            let _ = tx.send(ProvisionEvent::Progress {
                tool,
                downloaded,
                total,
            });
        }
    }
    file.flush().ok();
    let _ = tx.send(ProvisionEvent::Progress {
        tool,
        downloaded,
        total,
    });
    Ok(hex(&hasher.finalize()))
}

/// Rename `src` over `dest`, tolerating an existing destination on Windows.
fn replace_file(src: &Path, dest: &Path) -> Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).ok();
    }
    match fs::rename(src, dest) {
        Ok(()) => Ok(()),
        Err(_) if dest.exists() => {
            fs::remove_file(dest).with_context(|| format!("remove old {}", dest.display()))?;
            fs::rename(src, dest).with_context(|| format!("move into {}", dest.display()))
        }
        Err(err) => Err(err).with_context(|| format!("move into {}", dest.display())),
    }
}

/// Download an asset, verify it against a required SHA-256 digest, and remove
/// the temporary file on any failure. Verification is fail-closed: a missing
/// or mismatched digest never results in an installed binary.
async fn fetch_verified(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    tool: &'static str,
    size: Option<u64>,
    expected: &str,
    tx: &UnboundedSender<ProvisionEvent>,
) -> Result<()> {
    let hash = match download_to_file(client, url, dest, tool, size, tx).await {
        Ok(hash) => hash,
        Err(err) => {
            let _ = fs::remove_file(dest);
            return Err(err);
        }
    };
    let _ = tx.send(ProvisionEvent::Verifying { tool });
    if !hash.eq_ignore_ascii_case(expected) {
        let _ = fs::remove_file(dest);
        bail!("checksum mismatch for {tool} (expected {expected}, got {hash})");
    }
    Ok(())
}

async fn provision_ytdlp(
    client: &reqwest::Client,
    tx: &UnboundedSender<ProvisionEvent>,
) -> Result<PathBuf> {
    let tool = "yt-dlp";
    let release = fetch_release(client, YTDLP_RELEASE_API).await?;
    let asset = release
        .assets
        .iter()
        .find(|a| a.name == "yt-dlp.exe")
        .ok_or_else(|| anyhow!("yt-dlp release has no yt-dlp.exe asset"))?;
    let expected = ytdlp_checksum(client, &release).await.ok_or_else(|| {
        anyhow!("the yt-dlp release publishes no SHA-256 checksum; refusing to install an unverified binary")
    })?;

    let bin = paths::bin_dir();
    let tmp = bin.join("yt-dlp.exe.download");
    let final_path = bin.join("yt-dlp.exe");
    fetch_verified(client, &asset.browser_download_url, &tmp, tool, asset.size, &expected, tx).await?;
    replace_file(&tmp, &final_path)?;
    let _ = tx.send(ProvisionEvent::Installed {
        tool,
        path: final_path.clone(),
    });
    Ok(final_path)
}

fn extract_ffmpeg(zip_path: &Path, bin: &Path) -> Result<()> {
    let file = File::open(zip_path).with_context(|| format!("open {}", zip_path.display()))?;
    let mut archive = zip::ZipArchive::new(file).context("read FFmpeg archive")?;
    let mut wanted: [(&str, bool); 2] = [("ffmpeg.exe", false), ("ffprobe.exe", false)];
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).context("read archive entry")?;
        let name = entry
            .name()
            .with_context(|| format!("read name of archive entry {i}"))?
            .replace('\\', "/");
        for (file_name, done) in wanted.iter_mut() {
            if *done {
                continue;
            }
            if name.ends_with(&format!("/bin/{file_name}")) || name == format!("bin/{file_name}") {
                let tmp = bin.join(format!("{file_name}.extract"));
                {
                    let mut out = File::create(&tmp)
                        .with_context(|| format!("create {}", tmp.display()))?;
                    std::io::copy(&mut entry, &mut out).context("extract binary")?;
                    out.flush().ok();
                }
                replace_file(&tmp, &bin.join(file_name))?;
                *done = true;
            }
        }
    }
    for (file_name, done) in wanted {
        if !done {
            bail!("{file_name} was missing from the FFmpeg archive");
        }
    }
    Ok(())
}

async fn provision_ffmpeg(
    client: &reqwest::Client,
    tx: &UnboundedSender<ProvisionEvent>,
) -> Result<()> {
    let tool = "FFmpeg";
    let release = fetch_release(client, FFMPEG_RELEASE_API).await?;
    let asset = release
        .assets
        .iter()
        .find(|a| a.name == FFMPEG_ASSET)
        .ok_or_else(|| anyhow!("FFmpeg release has no {FFMPEG_ASSET} asset"))?;
    let expected = asset.digest.as_deref().and_then(parse_digest).ok_or_else(|| {
        anyhow!("the FFmpeg release publishes no SHA-256 digest; refusing to install an unverified binary")
    })?;

    let bin = paths::bin_dir();
    let tmp = bin.join("ffmpeg.download.zip");
    fetch_verified(client, &asset.browser_download_url, &tmp, tool, asset.size, &expected, tx).await?;

    let tmp2 = tmp.clone();
    let bin2 = bin.clone();
    let extracted = tokio::task::spawn_blocking(move || extract_ffmpeg(&tmp2, &bin2))
        .await
        .context("join archive extraction")?;
    let _ = fs::remove_file(&tmp);
    extracted?;
    let _ = tx.send(ProvisionEvent::Installed {
        tool,
        path: bin.join("ffmpeg.exe"),
    });
    Ok(())
}

/// Install whichever engine tools are missing. Never fails as a whole: per-tool
/// failures are reported as `ProvisionEvent::Failed` and the run always ends
/// with `ProvisionEvent::Finished`.
pub async fn provision_missing(tx: UnboundedSender<ProvisionEvent>) {
    let client = match http_client() {
        Ok(c) => c,
        Err(err) => {
            for tool in ["yt-dlp", "FFmpeg"] {
                if paths::find_binary(if tool == "FFmpeg" { "ffmpeg" } else { "yt-dlp" }).is_none() {
                    let _ = tx.send(ProvisionEvent::Failed {
                        tool,
                        error: format!("{err:#}"),
                    });
                }
            }
            let status = EngineStatus::detect();
            let _ = tx.send(ProvisionEvent::Finished {
                yt_dlp_ok: status.yt_dlp.is_some(),
                ffmpeg_ok: status.ffmpeg.is_some(),
            });
            return;
        }
    };

    if paths::find_binary("yt-dlp").is_none() {
        if let Err(err) = provision_ytdlp(&client, &tx).await {
            tracing::warn!("yt-dlp provisioning failed: {err:#}");
            let _ = tx.send(ProvisionEvent::Failed {
                tool: "yt-dlp",
                error: format!("{err:#}"),
            });
        }
    }
    if paths::find_binary("ffmpeg").is_none() {
        if let Err(err) = provision_ffmpeg(&client, &tx).await {
            tracing::warn!("FFmpeg provisioning failed: {err:#}");
            let _ = tx.send(ProvisionEvent::Failed {
                tool: "FFmpeg",
                error: format!("{err:#}"),
            });
        }
    }

    let status = EngineStatus::detect();
    let _ = tx.send(ProvisionEvent::Finished {
        yt_dlp_ok: status.yt_dlp.is_some(),
        ffmpeg_ok: status.ffmpeg.is_some(),
    });
}

/// Run [`provision_missing`] on a dedicated background thread. Events are
/// forwarded over the returned channel; `wake` is called after every event so a
/// GUI can schedule a repaint without polling on a timer.
pub fn spawn_provisioning(
    wake: impl Fn() + Send + Sync + 'static,
) -> std::sync::mpsc::Receiver<ProvisionEvent> {
    let (app_tx, app_rx) = std::sync::mpsc::channel::<ProvisionEvent>();
    let wake: std::sync::Arc<dyn Fn() + Send + Sync> = std::sync::Arc::new(wake);
    let tx_on_fail = app_tx.clone();
    let wake_on_fail = wake.clone();
    let spawned = std::thread::Builder::new()
        .name("kinet-provision".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(err) => {
                    let error = format!("failed to start provisioning runtime: {err}");
                    for (tool, bin) in [("yt-dlp", "yt-dlp"), ("FFmpeg", "ffmpeg")] {
                        if paths::find_binary(bin).is_none() {
                            let _ = app_tx.send(ProvisionEvent::Failed { tool, error: error.clone() });
                        }
                    }
                    let _ = app_tx.send(ProvisionEvent::Finished {
                        yt_dlp_ok: paths::find_binary("yt-dlp").is_some(),
                        ffmpeg_ok: paths::find_binary("ffmpeg").is_some(),
                    });
                    wake();
                    return;
                }
            };
            runtime.block_on(async move {
                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
                let forward = {
                    let wake = wake.clone();
                    tokio::spawn(async move {
                        while let Some(ev) = rx.recv().await {
                            if app_tx.send(ev).is_err() {
                                break;
                            }
                            wake();
                        }
                    })
                };
                provision_missing(tx).await;
                let _ = forward.await;
            });
        });
    if let Err(err) = spawned {
        tracing::error!("failed to spawn provisioning thread: {err}");
        let _ = tx_on_fail.send(ProvisionEvent::Finished {
            yt_dlp_ok: false,
            ffmpeg_ok: false,
        });
        wake_on_fail();
    }
    app_rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_formats_lowercase() {
        assert_eq!(hex(&[0x0a, 0xff, 0x00]), "0aff00");
    }

    #[test]
    fn parse_digest_requires_sha256_prefix_and_64_hex() {
        let good = format!("sha256:{}", "ab".repeat(32));
        assert_eq!(parse_digest(&good), Some("ab".repeat(32)));
        assert_eq!(parse_digest("sha512:abcd"), None);
        assert_eq!(parse_digest(&format!("sha256:{}", "zz".repeat(32))), None);
        assert_eq!(parse_digest("sha256:abcd"), None);
    }

    #[test]
    fn only_https_github_asset_urls_are_trusted() {
        assert!(is_trusted_download_url(
            "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/yt-dlp.exe"
        ));
        assert!(is_trusted_download_url(
            "https://objects.githubusercontent.com/github-production-release-asset-2e65be/abc"
        ));
        assert!(!is_trusted_download_url("http://github.com/yt-dlp/yt-dlp/releases/download/x/y"));
        assert!(!is_trusted_download_url("https://github.com.evil.example/asset.exe"));
        assert!(!is_trusted_download_url("https://evil.example/github.com/asset.exe"));
        assert!(!is_trusted_download_url("https://github.com:8443/asset.exe"));
        assert!(!is_trusted_download_url("https://user@github.com/asset.exe"));
        assert!(!is_trusted_download_url("file:///C:/Windows/System32/calc.exe"));
        assert!(!is_trusted_download_url(""));
    }
}
