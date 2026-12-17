use crate::process::{
    Error as ProcessError, RunSpec, run_command, validate_public_url, ytdlp_base_args,
};
use jd_download::publish::validate_name;
use jd_form::cancel::CancelToken;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    ffi::OsString,
    path::{Component, Path, PathBuf},
    time::Duration,
};
use thiserror::Error;

pub const SCHEMA_VERSION: u32 = 1;
const INSPECT_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_INSPECT_STDOUT: usize = 8 * 1024 * 1024;
const MAX_COMPONENT_LEN: usize = 160;

#[derive(Debug, Error)]
pub enum Error {
    #[error(transparent)]
    Process(#[from] ProcessError),
    #[error("yt-dlp returned invalid metadata JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("metadata JSON missing required identity fields")]
    MissingIdentity,
    #[error("rendered filename is invalid: {0}")]
    InvalidFilename(String),
    #[error("output path escapes approved destination directory")]
    PathEscape,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MediaFormat {
    pub format_id: String,
    pub ext: String,
    pub vcodec: Option<String>,
    pub acodec: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps_milli: Option<u32>,
    pub dynamic_range: Option<String>,
    pub language: Option<String>,
    pub tbr_kbps: Option<u32>,
    pub abr_kbps: Option<u32>,
    pub filesize: Option<u64>,
    pub filesize_approx: Option<u64>,
    pub protocol: Option<String>,
    pub format_note: Option<String>,
}

impl MediaFormat {
    #[must_use]
    pub fn has_video(&self) -> bool {
        self.vcodec.as_deref().is_some_and(|c| c != "none")
    }

    #[must_use]
    pub fn has_audio(&self) -> bool {
        self.acodec.as_deref().is_some_and(|c| c != "none")
    }

    #[must_use]
    pub fn estimated_bytes(&self) -> Option<u64> {
        self.filesize.or(self.filesize_approx)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SubtitleTrack {
    pub language: String,
    pub auto_generated: bool,
    pub formats: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MediaInfo {
    pub schema_version: u32,
    pub extractor: String,
    pub media_id: String,
    pub public_url: String,
    pub title: String,
    pub uploader: Option<String>,
    pub channel: Option<String>,
    pub duration_secs: Option<u64>,
    pub is_live: bool,
    pub ext: Option<String>,
    pub thumbnail_url: Option<String>,
    pub chapter_count: usize,
    pub formats: Vec<MediaFormat>,
    pub subtitles: Vec<SubtitleTrack>,
}

impl MediaInfo {
    #[must_use]
    pub fn dedup_key(&self, variant_key: &str) -> String {
        format!("{}:{}:{}", self.extractor, self.media_id, variant_key)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PlaylistEntry {
    pub index: u32,
    pub extractor: String,
    pub media_id: String,
    pub public_url: String,
    pub title: String,
    pub duration_secs: Option<u64>,
    pub uploader: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PlaylistInfo {
    pub schema_version: u32,
    pub extractor: String,
    pub playlist_id: String,
    pub public_url: String,
    pub title: String,
    pub uploader: Option<String>,
    pub total_count: Option<usize>,
    pub entries: Vec<PlaylistEntry>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TemplateConfig {
    pub video_template: String,
    pub playlist_template: String,
    pub audio_template: String,
    pub folder_template: Option<String>,
}

impl Default for TemplateConfig {
    fn default() -> Self {
        Self {
            video_template: "{title}.{ext}".to_owned(),
            playlist_template: "{index:03} - {title}.{ext}".to_owned(),
            audio_template: "{artist} - {title}.{ext}".to_owned(),
            folder_template: None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TemplateContext {
    pub title: String,
    pub ext: String,
    pub artist: Option<String>,
    pub extractor: String,
    pub media_id: String,
    pub playlist_title: Option<String>,
    pub playlist_index: Option<u32>,
    pub is_audio_only: bool,
}

pub async fn inspect_media(
    ytdlp_path: &Path,
    raw_url: &str,
    token: &CancelToken,
) -> Result<MediaInfo, Error> {
    let url = validate_public_url(raw_url)?;
    let mut args = ytdlp_base_args();
    args.push(OsString::from("--no-playlist"));
    args.push(OsString::from("--dump-single-json"));
    args.push(OsString::from("--skip-download"));
    args.push(OsString::from("--"));
    args.push(OsString::from(url.as_str()));
    let spec = RunSpec::new(ytdlp_path.to_path_buf(), args, INSPECT_TIMEOUT)
        .with_limits(MAX_INSPECT_STDOUT, 256 * 1024);
    let output = run_command(&spec, token).await?;
    parse_sanitized_media(&output.stdout, url.as_str())
}

pub fn parse_sanitized_media(raw_json: &str, fallback_url: &str) -> Result<MediaInfo, Error> {
    let value: Value = serde_json::from_str(raw_json)?;
    let extractor = str_field(&value, "extractor_key")
        .or_else(|| str_field(&value, "extractor"))
        .unwrap_or_else(|| "generic".to_owned());
    let media_id = str_field(&value, "id").ok_or(Error::MissingIdentity)?;
    let public_url = sanitize_public_url(str_field(&value, "webpage_url").as_deref(), fallback_url);
    let title = str_field(&value, "title").unwrap_or_else(|| media_id.clone());
    let uploader = str_field(&value, "uploader");
    let channel = str_field(&value, "channel");
    let duration_secs = number_u64(&value, "duration");
    let is_live = value
        .get("is_live")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let ext = str_field(&value, "ext");
    let thumbnail_url = str_field(&value, "thumbnail").filter(|u| validate_public_url(u).is_ok());
    let chapter_count = value
        .get("chapters")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let formats = parse_formats(value.get("formats"));
    let subtitles = parse_subtitles(value.get("subtitles"), value.get("automatic_captions"));
    Ok(MediaInfo {
        schema_version: SCHEMA_VERSION,
        extractor,
        media_id,
        public_url,
        title,
        uploader,
        channel,
        duration_secs,
        is_live,
        ext,
        thumbnail_url,
        chapter_count,
        formats,
        subtitles,
    })
}

fn sanitize_public_url(candidate: Option<&str>, fallback: &str) -> String {
    if let Some(raw) = candidate
        && let Ok(parsed) = validate_public_url(raw)
    {
        return parsed.into();
    }
    fallback.to_owned()
}

fn parse_formats(raw: Option<&Value>) -> Vec<MediaFormat> {
    let Some(items) = raw.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(format_id) = str_field(item, "format_id") else {
            continue;
        };
        let ext = str_field(item, "ext").unwrap_or_else(|| "unknown".to_owned());
        out.push(MediaFormat {
            format_id,
            ext,
            vcodec: str_field(item, "vcodec"),
            acodec: str_field(item, "acodec"),
            width: number_u32(item, "width"),
            height: number_u32(item, "height"),
            fps_milli: number_milli_u32(item, "fps"),
            dynamic_range: str_field(item, "dynamic_range"),
            language: str_field(item, "language"),
            tbr_kbps: number_u32(item, "tbr"),
            abr_kbps: number_u32(item, "abr"),
            filesize: number_u64(item, "filesize"),
            filesize_approx: number_u64(item, "filesize_approx"),
            protocol: str_field(item, "protocol"),
            format_note: str_field(item, "format_note"),
        });
    }
    out
}

fn parse_subtitles(manual: Option<&Value>, auto: Option<&Value>) -> Vec<SubtitleTrack> {
    let mut tracks = Vec::new();
    collect_sub_map(manual, false, &mut tracks);
    collect_sub_map(auto, true, &mut tracks);
    tracks
}

fn collect_sub_map(map: Option<&Value>, auto_generated: bool, out: &mut Vec<SubtitleTrack>) {
    let Some(obj) = map.and_then(Value::as_object) else {
        return;
    };
    for (lang, entries) in obj {
        let mut formats = Vec::new();
        if let Some(arr) = entries.as_array() {
            for entry in arr {
                if let Some(ext) = str_field(entry, "ext")
                    && !formats.contains(&ext)
                {
                    formats.push(ext);
                }
            }
        }
        out.push(SubtitleTrack {
            language: lang.clone(),
            auto_generated,
            formats,
        });
    }
}

pub(crate) fn str_field(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

pub(crate) fn number_u64(value: &Value, key: &str) -> Option<u64> {
    let v = value.get(key)?;
    if let Some(n) = v.as_u64() {
        return Some(n);
    }
    let f = v.as_f64()?;
    if f.is_finite() && f >= 0.0 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Some(f.round() as u64)
    } else {
        None
    }
}

fn number_u32(value: &Value, key: &str) -> Option<u32> {
    number_u64(value, key).and_then(|n| u32::try_from(n).ok())
}

fn number_milli_u32(value: &Value, key: &str) -> Option<u32> {
    let f = value.get(key)?.as_f64()?;
    if f.is_finite() && f >= 0.0 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        u32::try_from((f * 1000.0).round() as u64).ok()
    } else {
        None
    }
}

#[must_use]
pub fn sanitize_component(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_control()
            || "<>:\"/\\|?*".contains(ch)
            || matches!(
                ch,
                '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
            )
        {
            cleaned.push('_');
        } else {
            cleaned.push(ch);
        }
    }
    let trimmed = cleaned.trim().trim_matches('.');
    let truncated: String = trimmed.chars().take(MAX_COMPONENT_LEN).collect();
    let final_str = truncated.trim().trim_end_matches('.');
    if final_str.is_empty() {
        "media".to_owned()
    } else {
        final_str.to_owned()
    }
}

pub fn render_filename(
    config: &TemplateConfig,
    ctx: &TemplateContext,
    custom_template: Option<&str>,
) -> Result<String, Error> {
    let template = custom_template.unwrap_or_else(|| {
        if ctx.playlist_index.is_some() {
            &config.playlist_template
        } else if ctx.is_audio_only {
            &config.audio_template
        } else {
            &config.video_template
        }
    });
    let index_padded = ctx
        .playlist_index
        .map_or_else(|| "000".to_owned(), |i| format!("{i:03}"));
    let artist = ctx
        .artist
        .as_deref()
        .map_or_else(|| "Unknown Artist".to_owned(), sanitize_component);
    let title = sanitize_component(&ctx.title);
    let ext = sanitize_component(&ctx.ext);
    let extractor = sanitize_component(&ctx.extractor);
    let media_id = sanitize_component(&ctx.media_id);
    let rendered = template
        .replace("{index:03}", &index_padded)
        .replace("{index}", &ctx.playlist_index.unwrap_or(0).to_string())
        .replace("{title}", &title)
        .replace("{artist}", &artist)
        .replace("{uploader}", &artist)
        .replace("{extractor}", &extractor)
        .replace("{id}", &media_id)
        .replace("{ext}", &ext);
    let candidate = sanitize_component(&rendered);
    validate_name(&candidate).map_err(|e| Error::InvalidFilename(e.to_string()))?;
    Ok(candidate)
}

pub fn render_relative_path(
    config: &TemplateConfig,
    ctx: &TemplateContext,
    custom_template: Option<&str>,
) -> Result<PathBuf, Error> {
    let file_name = render_filename(config, ctx, custom_template)?;
    let Some(folder_tpl) = &config.folder_template else {
        return Ok(PathBuf::from(file_name));
    };
    let mut path = PathBuf::new();
    for segment in folder_tpl.split(['/', '\\']) {
        let trimmed = segment.trim();
        if trimmed.is_empty() {
            continue;
        }
        let artist = ctx
            .artist
            .as_deref()
            .map_or_else(|| "Unknown Artist".to_owned(), sanitize_component);
        let playlist = ctx
            .playlist_title
            .as_deref()
            .map_or_else(|| "Playlist".to_owned(), sanitize_component);
        let resolved = trimmed
            .replace("{artist}", &artist)
            .replace("{uploader}", &artist)
            .replace("{playlist}", &playlist)
            .replace("{extractor}", &sanitize_component(&ctx.extractor));
        let clean = sanitize_component(&resolved);
        validate_name(&clean).map_err(|e| Error::InvalidFilename(e.to_string()))?;
        path.push(clean);
    }
    path.push(file_name);
    Ok(path)
}

pub fn contain_path(root: &Path, relative: &Path) -> Result<PathBuf, Error> {
    if !root.is_absolute() || relative.is_absolute() {
        return Err(Error::PathEscape);
    }
    let mut out = root.to_path_buf();
    for comp in relative.components() {
        match comp {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(Error::PathEscape);
            }
        }
    }
    if !out.starts_with(root) || out == root {
        return Err(Error::PathEscape);
    }
    Ok(out)
}
