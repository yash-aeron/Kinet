//! Download presets. A preset maps to `yt-dlp` format-selection and
//! post-processing arguments.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MediaKind {
    Video,
    Audio,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    #[default]
    Best,
    P2160,
    P1440,
    P1080,
    P720,
    Mp3_320,
    Mp3_192,
    M4a,
    Custom,
}

impl Preset {
    pub const ALL: [Preset; 8] = [
        Preset::Best,
        Preset::P2160,
        Preset::P1440,
        Preset::P1080,
        Preset::P720,
        Preset::Mp3_320,
        Preset::Mp3_192,
        Preset::M4a,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Preset::Best => "Best quality",
            Preset::P2160 => "2160p",
            Preset::P1440 => "1440p",
            Preset::P1080 => "1080p",
            Preset::P720 => "720p",
            Preset::Mp3_320 => "MP3 320k",
            Preset::Mp3_192 => "MP3 192k",
            Preset::M4a => "M4A",
            Preset::Custom => "Custom",
        }
    }

    pub fn kind(self) -> MediaKind {
        match self {
            Preset::Mp3_320 | Preset::Mp3_192 | Preset::M4a => MediaKind::Audio,
            _ => MediaKind::Video,
        }
    }

    pub fn is_audio(self) -> bool {
        self.kind() == MediaKind::Audio
    }

    /// `-f` selection, `-S` sort, and post-processing args for non-custom presets.
    pub fn ytdlp_args(self) -> Vec<String> {
        let mut args: Vec<String> = Vec::new();
        let height: Option<u32> = match self {
            Preset::Best | Preset::Custom => None,
            Preset::P2160 => Some(2160),
            Preset::P1440 => Some(1440),
            Preset::P1080 => Some(1080),
            Preset::P720 => Some(720),
            _ => None,
        };
        if let Some(h) = height {
            args.extend(
                [
                    "-f",
                    &format!("bv*[height<={h}]+ba/b[height<={h}]/b"),
                    "-S",
                    "res,ext:mp4:m4a",
                ]
                .map(String::from),
            );
        }
        match self {
            Preset::Best => args.extend(["--format-sort", "res,ext:mp4:m4a"].map(String::from)),
            Preset::Mp3_320 => args.extend(
                ["-x", "--audio-format", "mp3", "--audio-quality", "320K"].map(String::from),
            ),
            Preset::Mp3_192 => args.extend(
                ["-x", "--audio-format", "mp3", "--audio-quality", "192K"].map(String::from),
            ),
            Preset::M4a => {
                args.extend(["-x", "--audio-format", "m4a", "--audio-quality", "0"].map(String::from))
            }
            _ => {}
        }
        args
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_presets_are_audio() {
        assert!(Preset::Mp3_320.is_audio());
        assert!(Preset::M4a.is_audio());
        assert!(!Preset::P1080.is_audio());
    }

    #[test]
    fn height_presets_cap_height() {
        let args = Preset::P1080.ytdlp_args();
        assert!(args.iter().any(|a| a.contains("height<=1080")));
    }
}
