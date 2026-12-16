//! Persistent user settings stored as JSON in `%APPDATA%\Kinet\settings.json`.

use std::path::PathBuf;

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

use crate::paths;
use crate::presets::Preset;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CookieSource {
    #[default]
    None,
    Chrome,
    Edge,
    Firefox,
    Brave,
    Opera,
    Vivaldi,
}

impl CookieSource {
    pub const ALL: [CookieSource; 7] = [
        CookieSource::None,
        CookieSource::Chrome,
        CookieSource::Edge,
        CookieSource::Firefox,
        CookieSource::Brave,
        CookieSource::Opera,
        CookieSource::Vivaldi,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CookieSource::None => "Off",
            CookieSource::Chrome => "Chrome",
            CookieSource::Edge => "Edge",
            CookieSource::Firefox => "Firefox",
            CookieSource::Brave => "Brave",
            CookieSource::Opera => "Opera",
            CookieSource::Vivaldi => "Vivaldi",
        }
    }

    /// Value passed to `yt-dlp --cookies-from-browser`.
    pub fn ytdlp_key(self) -> Option<&'static str> {
        match self {
            CookieSource::None => None,
            CookieSource::Chrome => Some("chrome"),
            CookieSource::Edge => Some("edge"),
            CookieSource::Firefox => Some("firefox"),
            CookieSource::Brave => Some("brave"),
            CookieSource::Opera => Some("opera"),
            CookieSource::Vivaldi => Some("vivaldi"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Absolute folder downloads are written under.
    pub download_root: String,
    /// Filename template, relative to the download root.
    /// Placeholders: {playlist} {channel} {title} {id} {index} {ext}.
    pub template: String,
    /// Parallel downloads (1..=8).
    pub concurrency: usize,
    /// Last selected preset (restored on launch).
    pub default_preset: Preset,
    /// Raw `-f` value used when preset == Custom.
    pub custom_format: String,
    /// Extra yt-dlp args appended verbatim (shell-split like).
    pub extra_args: String,
    pub cookies_browser: CookieSource,
    pub embed_subs: bool,
    pub embed_thumbnail: bool,
    pub embed_metadata: bool,
    pub subtitle_langs: String,
    pub sponsorblock: bool,
    pub clipboard_watch: bool,
    pub reduced_motion: bool,
    /// 0.0..=1.0 aurora background strength.
    pub aurora_intensity: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            download_root: paths::default_download_root().to_string_lossy().into_owned(),
            template: "{playlist}/{title} [{id}].{ext}".to_owned(),
            concurrency: 3,
            default_preset: Preset::Best,
            custom_format: String::new(),
            extra_args: String::new(),
            cookies_browser: CookieSource::None,
            embed_subs: false,
            embed_thumbnail: true,
            embed_metadata: true,
            subtitle_langs: "en.*,en".to_owned(),
            sponsorblock: false,
            clipboard_watch: true,
            reduced_motion: false,
            aurora_intensity: 0.7,
        }
    }
}

impl Settings {
    pub fn download_root_path(&self) -> PathBuf {
        let raw = self.download_root.trim();
        if raw.is_empty() {
            paths::default_download_root()
        } else {
            PathBuf::from(raw)
        }
    }

    pub fn clamped(mut self) -> Self {
        self.concurrency = self.concurrency.clamp(1, 8);
        self.aurora_intensity = self.aurora_intensity.clamp(0.0, 1.0);
        if self.template.trim().is_empty() {
            self.template = Self::default().template;
        }
        self
    }

    pub fn load() -> Self {
        let path = paths::settings_path();
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str::<Settings>(&text)
                .map(Settings::clamped)
                .unwrap_or_else(|err| {
                    tracing::warn!("invalid settings at {}: {err}", path.display());
                    Settings::default().clamped()
                }),
            Err(_) => Settings::default().clamped(),
        }
    }

    pub fn save(&self) -> Result<()> {
        let path = paths::settings_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).ok();
        }
        let json = serde_json::to_string_pretty(self).context("serialize settings")?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json).context("write settings temp file")?;
        std::fs::rename(&tmp, &path).context("replace settings file")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_clamp_cleanly() {
        let s = Settings::default().clamped();
        assert!((1..=8).contains(&s.concurrency));
        assert!(!s.template.is_empty());
    }

    #[test]
    fn roundtrip_json() {
        let s = Settings::default();
        let json = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(s, back);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let back: Settings = serde_json::from_str("{\"concurrency\": 5}").unwrap();
        assert_eq!(back.concurrency, 5);
        assert_eq!(back.template, Settings::default().template);
    }
}
