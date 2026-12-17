use crate::process::{Error as ProcessError, validate_arg};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("invalid format selector or option: {0}")]
    InvalidSelector(String),
    #[error(transparent)]
    Process(#[from] ProcessError),
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QualityPreset {
    #[default]
    Best,
    Max8K,
    Max4K,
    Max1440p,
    Max1080p,
    Max720p,
    Max480p,
    Max360p,
    Lowest,
    CompatMp4,
    AudioOnly,
    Custom(String),
}

impl QualityPreset {
    #[must_use]
    pub fn parse_label(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "best" => Some(Self::Best),
            "8k" | "4320p" | "max8k" => Some(Self::Max8K),
            "4k" | "2160p" | "max4k" => Some(Self::Max4K),
            "1440p" | "2k" | "max1440p" => Some(Self::Max1440p),
            "1080p" | "fhd" | "max1080p" => Some(Self::Max1080p),
            "720p" | "hd" | "max720p" => Some(Self::Max720p),
            "480p" | "sd" | "max480p" => Some(Self::Max480p),
            "360p" | "max360p" => Some(Self::Max360p),
            "lowest" | "worst" => Some(Self::Lowest),
            "compat" | "compat_mp4" | "mp4" => Some(Self::CompatMp4),
            "audio" | "audio_only" => Some(Self::AudioOnly),
            other if other.starts_with("custom:") => Some(Self::Custom(raw.trim()[7..].to_owned())),
            _ => None,
        }
    }

    #[must_use]
    pub fn variant_key(&self) -> String {
        match self {
            Self::Best => "best".to_owned(),
            Self::Max8K => "max_4320p".to_owned(),
            Self::Max4K => "max_2160p".to_owned(),
            Self::Max1440p => "max_1440p".to_owned(),
            Self::Max1080p => "max_1080p".to_owned(),
            Self::Max720p => "max_720p".to_owned(),
            Self::Max480p => "max_480p".to_owned(),
            Self::Max360p => "max_360p".to_owned(),
            Self::Lowest => "lowest".to_owned(),
            Self::CompatMp4 => "compat_mp4".to_owned(),
            Self::AudioOnly => "audio_only".to_owned(),
            Self::Custom(expr) => format!("custom:{expr}"),
        }
    }

    #[must_use]
    pub const fn max_height(&self) -> Option<u32> {
        match self {
            Self::Max8K => Some(4320),
            Self::Max4K => Some(2160),
            Self::Max1440p => Some(1440),
            Self::Max1080p => Some(1080),
            Self::Max720p => Some(720),
            Self::Max480p => Some(480),
            Self::Max360p => Some(360),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioFormat {
    #[default]
    Original,
    Mp3320,
    Mp3192,
    Mp3128,
    Aac,
    Opus,
    Flac,
    Wav,
    Custom(String),
}

impl AudioFormat {
    #[must_use]
    pub fn parse_label(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "original" | "best" => Some(Self::Original),
            "mp3" | "mp3_320" | "mp3-320" => Some(Self::Mp3320),
            "mp3_192" | "mp3-192" => Some(Self::Mp3192),
            "mp3_128" | "mp3-128" => Some(Self::Mp3128),
            "aac" | "m4a" => Some(Self::Aac),
            "opus" => Some(Self::Opus),
            "flac" => Some(Self::Flac),
            "wav" => Some(Self::Wav),
            other if other.starts_with("custom:") => Some(Self::Custom(raw.trim()[7..].to_owned())),
            _ => None,
        }
    }

    #[must_use]
    pub fn ytdlp_audio_args(&self) -> Vec<OsString> {
        match self {
            Self::Original => vec![OsString::from("-x")],
            Self::Mp3320 => vec![
                OsString::from("-x"),
                OsString::from("--audio-format"),
                OsString::from("mp3"),
                OsString::from("--audio-quality"),
                OsString::from("320K"),
            ],
            Self::Mp3192 => vec![
                OsString::from("-x"),
                OsString::from("--audio-format"),
                OsString::from("mp3"),
                OsString::from("--audio-quality"),
                OsString::from("192K"),
            ],
            Self::Mp3128 => vec![
                OsString::from("-x"),
                OsString::from("--audio-format"),
                OsString::from("mp3"),
                OsString::from("--audio-quality"),
                OsString::from("128K"),
            ],
            Self::Aac => vec![
                OsString::from("-x"),
                OsString::from("--audio-format"),
                OsString::from("m4a"),
                OsString::from("--audio-quality"),
                OsString::from("0"),
            ],
            Self::Opus => vec![
                OsString::from("-x"),
                OsString::from("--audio-format"),
                OsString::from("opus"),
                OsString::from("--audio-quality"),
                OsString::from("0"),
            ],
            Self::Flac => vec![
                OsString::from("-x"),
                OsString::from("--audio-format"),
                OsString::from("flac"),
            ],
            Self::Wav => vec![
                OsString::from("-x"),
                OsString::from("--audio-format"),
                OsString::from("wav"),
            ],
            Self::Custom(fmt) => vec![
                OsString::from("-x"),
                OsString::from("--audio-format"),
                OsString::from(fmt),
            ],
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct SubtitleOptions {
    pub enabled: bool,
    pub languages: Vec<String>,
    pub include_auto: bool,
    pub embed: bool,
    pub convert_format: Option<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct SidecarOptions {
    pub write_info_json: bool,
    pub write_thumbnail: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MetadataOptions {
    pub embed_metadata: bool,
    pub embed_chapters: bool,
    pub embed_thumbnail_for_audio: bool,
    pub sidecars: SidecarOptions,
}

impl Default for MetadataOptions {
    fn default() -> Self {
        Self {
            embed_metadata: true,
            embed_chapters: true,
            embed_thumbnail_for_audio: true,
            sidecars: SidecarOptions::default(),
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct StreamPreference {
    pub exact_video_id: Option<String>,
    pub exact_audio_id: Option<String>,
    pub prefer_hdr: Option<bool>,
    pub max_fps: Option<u32>,
    pub preferred_vcodec: Option<String>,
    pub preferred_audio_languages: Vec<String>,
    pub multi_audio: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct MediaPreferences {
    pub quality: QualityPreset,
    pub audio_format: AudioFormat,
    pub subtitles: SubtitleOptions,
    pub metadata: MetadataOptions,
    pub streams: StreamPreference,
}

impl MediaPreferences {
    #[must_use]
    pub fn is_audio_only(&self) -> bool {
        matches!(self.quality, QualityPreset::AudioOnly)
    }

    #[must_use]
    pub fn variant_key(&self) -> String {
        if let Some(vid) = &self.streams.exact_video_id {
            if let Some(aid) = &self.streams.exact_audio_id {
                return format!("exact:{vid}+{aid}");
            }
            return format!("exact:{vid}");
        }
        if self.is_audio_only() {
            return format!("audio:{:?}", self.audio_format).to_ascii_lowercase();
        }
        self.quality.variant_key()
    }

    pub fn format_selector(&self) -> Result<String, Error> {
        if let Some(vid) = &self.streams.exact_video_id {
            validate_stream_id(vid)?;
            if let Some(aid) = &self.streams.exact_audio_id {
                validate_stream_id(aid)?;
                return Ok(format!("{vid}+{aid}"));
            }
            return Ok(vid.clone());
        }
        if let Some(aid) = &self.streams.exact_audio_id {
            validate_stream_id(aid)?;
            return Ok(aid.clone());
        }
        let audio_filter = build_audio_filter(&self.streams);
        let video_extra = build_video_filter(&self.streams);
        let selector = match &self.quality {
            QualityPreset::Best => {
                format!("bestvideo{video_extra}+bestaudio{audio_filter}/best{video_extra}/best")
            }
            QualityPreset::Lowest => {
                format!("worstvideo{video_extra}+worstaudio{audio_filter}/worst")
            }
            QualityPreset::CompatMp4 => format!(
                "bestvideo[vcodec^=avc1]{video_extra}+bestaudio[acodec^=mp4a]{audio_filter}/best[ext=mp4]/best"
            ),
            QualityPreset::AudioOnly => format!("bestaudio{audio_filter}/bestaudio/best"),
            QualityPreset::Custom(expr) => {
                validate_custom_selector(expr)?;
                expr.clone()
            }
            other => {
                let h = other.max_height().unwrap_or(1080);
                format!(
                    "bestvideo[height<={h}]{video_extra}+bestaudio{audio_filter}/best[height<={h}]/best"
                )
            }
        };
        Ok(selector)
    }

    pub fn build_ytdlp_args(&self, has_ffmpeg: bool) -> Result<Vec<OsString>, Error> {
        let mut args = Vec::new();
        let selector = self.format_selector()?;
        validate_arg(&selector)?;
        args.push(OsString::from("-f"));
        args.push(OsString::from(selector));
        if self.streams.multi_audio && has_ffmpeg {
            args.push(OsString::from("--audio-multistreams"));
        }
        if matches!(self.quality, QualityPreset::CompatMp4) && has_ffmpeg {
            args.push(OsString::from("--merge-output-format"));
            args.push(OsString::from("mp4"));
        }
        if self.is_audio_only() {
            args.extend(self.audio_format.ytdlp_audio_args());
        }
        if self.subtitles.enabled {
            args.push(OsString::from("--write-subs"));
            if self.subtitles.include_auto {
                args.push(OsString::from("--write-auto-subs"));
            }
            if !self.subtitles.languages.is_empty() {
                let langs = self.subtitles.languages.join(",");
                validate_arg(&langs)?;
                args.push(OsString::from("--sub-langs"));
                args.push(OsString::from(langs));
            }
            if self.subtitles.embed && has_ffmpeg {
                args.push(OsString::from("--embed-subs"));
            }
            if let Some(fmt) = &self.subtitles.convert_format
                && has_ffmpeg
            {
                validate_arg(fmt)?;
                args.push(OsString::from("--convert-subs"));
                args.push(OsString::from(fmt));
            }
        }
        if self.metadata.embed_metadata && has_ffmpeg {
            args.push(OsString::from("--embed-metadata"));
        }
        if self.metadata.embed_chapters && has_ffmpeg {
            args.push(OsString::from("--embed-chapters"));
        }
        if self.metadata.embed_thumbnail_for_audio && self.is_audio_only() && has_ffmpeg {
            args.push(OsString::from("--embed-thumbnail"));
        }
        if self.metadata.sidecars.write_info_json {
            args.push(OsString::from("--write-info-json"));
        }
        if self.metadata.sidecars.write_thumbnail {
            args.push(OsString::from("--write-thumbnail"));
        }
        Ok(args)
    }
}

fn build_video_filter(pref: &StreamPreference) -> String {
    let mut filter = String::new();
    if let Some(fps) = pref.max_fps {
        use std::fmt::Write;
        let _ = write!(&mut filter, "[fps<={fps}]");
    }
    if let Some(hdr) = pref.prefer_hdr {
        if hdr {
            filter.push_str("[dynamic_range!=SDR]");
        } else {
            filter.push_str("[dynamic_range=SDR]");
        }
    }
    if let Some(vcodec) = &pref.preferred_vcodec {
        let clean: String = vcodec
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '.')
            .collect();
        if !clean.is_empty() {
            use std::fmt::Write;
            let _ = write!(&mut filter, "[vcodec^={clean}]");
        }
    }
    filter
}

fn build_audio_filter(pref: &StreamPreference) -> String {
    if let Some(first_lang) = pref.preferred_audio_languages.first() {
        let clean: String = first_lang
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if !clean.is_empty() {
            return format!("[language^={clean}]");
        }
    }
    String::new()
}

fn validate_stream_id(id: &str) -> Result<(), Error> {
    if id.is_empty()
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(Error::InvalidSelector(id.to_owned()));
    }
    Ok(())
}

fn validate_custom_selector(expr: &str) -> Result<(), Error> {
    let trimmed = expr.trim();
    if trimmed.is_empty() || trimmed.len() > 256 || trimmed.starts_with('-') {
        return Err(Error::InvalidSelector(expr.to_owned()));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(Error::InvalidSelector(expr.to_owned()));
    }
    Ok(())
}
