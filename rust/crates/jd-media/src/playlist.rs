use crate::{
    metadata::{
        Error as MetadataError, PlaylistEntry, PlaylistInfo, SCHEMA_VERSION, number_u64, str_field,
    },
    process::{RunSpec, run_command, validate_public_url, ytdlp_base_args},
    routing::is_mixed_video_and_playlist,
};
use jd_form::cancel::CancelToken;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashSet, ffi::OsString, path::Path, time::Duration};
use thiserror::Error;
use url::Url;

const PLAYLIST_TIMEOUT: Duration = Duration::from_secs(90);
const MAX_PLAYLIST_STDOUT: usize = 16 * 1024 * 1024;
pub const DEFAULT_LARGE_PLAYLIST_THRESHOLD: usize = 50;
pub const DEFAULT_MAX_ITEMS: usize = 200;

#[derive(Debug, Error)]
pub enum Error {
    #[error(transparent)]
    Metadata(#[from] MetadataError),
    #[error("invalid playlist range expression: {0}")]
    InvalidRange(String),
    #[error("playlist has {count} items which exceeds confirmation threshold {threshold}")]
    ConfirmationRequired { count: usize, threshold: usize },
    #[error("mixed video and playlist URL requires explicit choice")]
    MixedUrlAsk,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MixedUrlPolicy {
    #[default]
    AskDefaultSingle,
    SingleVideo,
    FullPlaylist,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaylistOrder {
    #[default]
    Forward,
    Reverse,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PlaylistRequest {
    pub range: Option<String>,
    pub max_items: usize,
    pub large_threshold: usize,
    pub confirmed_large: bool,
    pub order: PlaylistOrder,
    pub title_filter: Option<String>,
    pub mixed_policy: MixedUrlPolicy,
}

impl Default for PlaylistRequest {
    fn default() -> Self {
        Self {
            range: None,
            max_items: DEFAULT_MAX_ITEMS,
            large_threshold: DEFAULT_LARGE_PLAYLIST_THRESHOLD,
            confirmed_large: false,
            order: PlaylistOrder::Forward,
            title_filter: None,
            mixed_policy: MixedUrlPolicy::AskDefaultSingle,
        }
    }
}

pub fn parse_range(expr: &str) -> Result<Vec<u32>, Error> {
    let mut indices = Vec::new();
    let mut seen = HashSet::new();
    for part in expr.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            return Err(Error::InvalidRange(expr.to_owned()));
        }
        if let Some((start_s, end_s)) = trimmed.split_once('-') {
            let start: u32 = start_s
                .trim()
                .parse()
                .map_err(|_| Error::InvalidRange(expr.to_owned()))?;
            let end: u32 = end_s
                .trim()
                .parse()
                .map_err(|_| Error::InvalidRange(expr.to_owned()))?;
            if start == 0 || end < start || end - start > 10_000 {
                return Err(Error::InvalidRange(expr.to_owned()));
            }
            for idx in start..=end {
                if seen.insert(idx) {
                    indices.push(idx);
                }
            }
        } else {
            let idx: u32 = trimmed
                .parse()
                .map_err(|_| Error::InvalidRange(expr.to_owned()))?;
            if idx == 0 {
                return Err(Error::InvalidRange(expr.to_owned()));
            }
            if seen.insert(idx) {
                indices.push(idx);
            }
        }
    }
    if indices.is_empty() {
        return Err(Error::InvalidRange(expr.to_owned()));
    }
    Ok(indices)
}

pub async fn inspect_playlist(
    ytdlp_path: &Path,
    raw_url: &str,
    req: &PlaylistRequest,
    token: &CancelToken,
) -> Result<PlaylistInfo, Error> {
    let url = validate_public_url(raw_url).map_err(MetadataError::from)?;
    if is_mixed_video_and_playlist(&url) && req.mixed_policy == MixedUrlPolicy::AskDefaultSingle {
        return Err(Error::MixedUrlAsk);
    }
    let range_arg = match &req.range {
        Some(expr) => {
            let _ = parse_range(expr)?;
            expr.clone()
        }
        None => format!("1:{}", req.max_items.max(1)),
    };
    let mut args = ytdlp_base_args();
    args.push(OsString::from("--flat-playlist"));
    args.push(OsString::from("--dump-single-json"));
    args.push(OsString::from("--skip-download"));
    if req.mixed_policy == MixedUrlPolicy::SingleVideo {
        args.push(OsString::from("--no-playlist"));
    } else {
        args.push(OsString::from("--yes-playlist"));
        args.push(OsString::from("--playlist-items"));
        args.push(OsString::from(range_arg));
    }
    args.push(OsString::from("--"));
    args.push(OsString::from(url.as_str()));
    let spec = RunSpec::new(ytdlp_path.to_path_buf(), args, PLAYLIST_TIMEOUT)
        .with_limits(MAX_PLAYLIST_STDOUT, 256 * 1024);
    let output = run_command(&spec, token)
        .await
        .map_err(MetadataError::from)?;
    let mut info = parse_playlist_json(&output.stdout, &url)?;
    apply_filters_and_order(&mut info, req);
    let total = info.total_count.unwrap_or(info.entries.len());
    if !req.confirmed_large && total > req.large_threshold {
        return Err(Error::ConfirmationRequired {
            count: total,
            threshold: req.large_threshold,
        });
    }
    Ok(info)
}

pub fn parse_playlist_json(raw: &str, fallback_url: &Url) -> Result<PlaylistInfo, Error> {
    let val: Value = serde_json::from_str(raw).map_err(MetadataError::from)?;
    let extractor = str_field(&val, "extractor_key")
        .or_else(|| str_field(&val, "extractor"))
        .unwrap_or_else(|| "generic".to_owned());
    let playlist_id = str_field(&val, "id").unwrap_or_else(|| "playlist".to_owned());
    let title = str_field(&val, "title").unwrap_or_else(|| playlist_id.clone());
    let uploader = str_field(&val, "uploader");
    let total_count = val
        .get("playlist_count")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok());
    let mut entries = Vec::new();
    if let Some(arr) = val.get("entries").and_then(Value::as_array) {
        for (pos, item) in arr.iter().enumerate() {
            if item.is_null() {
                continue;
            }
            let Some(media_id) = str_field(item, "id") else {
                continue;
            };
            let entry_url = str_field(item, "webpage_url")
                .or_else(|| str_field(item, "url"))
                .filter(|u| validate_public_url(u).is_ok())
                .unwrap_or_else(|| fallback_url.as_str().to_owned());
            let entry_title = str_field(item, "title").unwrap_or_else(|| media_id.clone());
            let entry_extractor = str_field(item, "ie_key")
                .or_else(|| str_field(item, "extractor_key"))
                .unwrap_or_else(|| extractor.clone());
            let index = u32::try_from(pos + 1).unwrap_or(u32::MAX);
            entries.push(PlaylistEntry {
                index,
                extractor: entry_extractor,
                media_id,
                public_url: entry_url,
                title: entry_title,
                duration_secs: number_u64(item, "duration"),
                uploader: str_field(item, "uploader").or_else(|| uploader.clone()),
            });
        }
    }
    Ok(PlaylistInfo {
        schema_version: SCHEMA_VERSION,
        extractor,
        playlist_id,
        public_url: fallback_url.as_str().to_owned(),
        title,
        uploader,
        total_count,
        entries,
    })
}

fn apply_filters_and_order(info: &mut PlaylistInfo, req: &PlaylistRequest) {
    if let Some(needle) = &req.title_filter {
        let lower = needle.to_ascii_lowercase();
        info.entries
            .retain(|e| e.title.to_ascii_lowercase().contains(&lower));
    }
    if req.order == PlaylistOrder::Reverse {
        info.entries.reverse();
    }
    if info.entries.len() > req.max_items {
        info.entries.truncate(req.max_items);
    }
}

#[must_use]
pub fn dedup_playlist_entries<S: std::hash::BuildHasher>(
    entries: Vec<PlaylistEntry>,
    variant_key: &str,
    already_known: &HashSet<String, S>,
) -> Vec<PlaylistEntry> {
    let mut seen: HashSet<String> = already_known.iter().cloned().collect();
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        let key = format!("{}:{}:{variant_key}", entry.extractor, entry.media_id);
        if seen.insert(key) {
            out.push(entry);
        }
    }
    out
}
