pub mod clipboard;
pub mod conditions;
pub mod document;
pub mod engine;
pub mod facts;
pub mod identity;
pub mod rules;
pub mod store;

use crate::{cyberfile, filester, gofile, grab, pixeldrain, publish::validate_name};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    path::{Component, Path},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CollectionError {
    InvalidRegex(String),
    InvalidRuleId,
    InvalidRuleName,
    DuplicateRuleId(String),
    RuleNotFound(String),
    InvalidPath(String),
    InvalidFilename(String),
    UnsafeUrl(String),
    UnsupportedSchemaVersion(u32),
    InvalidJson(String),
    LimitExceeded(&'static str),
}

impl fmt::Display for CollectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRegex(msg) => write!(f, "invalid regex pattern: {msg}"),
            Self::InvalidRuleId => f.write_str("invalid rule identifier"),
            Self::InvalidRuleName => f.write_str("invalid rule name"),
            Self::DuplicateRuleId(id) => write!(f, "duplicate rule identifier: {id}"),
            Self::RuleNotFound(id) => write!(f, "rule not found: {id}"),
            Self::InvalidPath(path) => write!(f, "unsafe or invalid destination path: {path}"),
            Self::InvalidFilename(name) => write!(f, "unsafe or invalid filename: {name}"),
            Self::UnsafeUrl(reason) => write!(f, "unsafe URL rejected: {reason}"),
            Self::UnsupportedSchemaVersion(v) => {
                write!(f, "unsupported rule bundle schema version: {v}")
            }
            Self::InvalidJson(msg) => write!(f, "invalid rule bundle JSON: {msg}"),
            Self::LimitExceeded(kind) => write!(f, "limit exceeded: {kind}"),
        }
    }
}

impl std::error::Error for CollectionError {}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    #[default]
    Direct,
    GoFile,
    Bunkr,
    Pixeldrain,
    Filester,
    Cyberfile,
    Media,
}

impl ProviderKind {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::GoFile => "gofile",
            Self::Bunkr => "bunkr",
            Self::Pixeldrain => "pixeldrain",
            Self::Filester => "filester",
            Self::Cyberfile => "cyberfile",
            Self::Media => "media",
        }
    }

    #[must_use]
    pub fn detect(url: &Url) -> Self {
        if gofile::is_share(url) || gofile::is_entry(url).unwrap_or(false) {
            return Self::GoFile;
        }
        if grab::is_album(url) || grab::is_file_page(url) {
            return Self::Bunkr;
        }
        if pixeldrain::parse_target(url).is_some() {
            return Self::Pixeldrain;
        }
        if filester::is_file(url) || filester::is_folder(url) {
            return Self::Filester;
        }
        if cyberfile::is_supported(url) {
            return Self::Cyberfile;
        }
        if is_media_handoff_url(url) {
            return Self::Media;
        }
        Self::Direct
    }
}

#[must_use]
pub fn is_media_handoff_url(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let lower = host.to_ascii_lowercase();
    let base = lower.strip_prefix("www.").unwrap_or(&lower);
    matches!(
        base,
        "youtube.com"
            | "m.youtube.com"
            | "youtu.be"
            | "vimeo.com"
            | "twitch.tv"
            | "soundcloud.com"
            | "dailymotion.com"
            | "media.example.test"
    )
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum FileCategory {
    Archive,
    Video,
    Audio,
    Image,
    Document,
    #[default]
    Other,
}

impl FileCategory {
    #[must_use]
    pub fn from_extension(ext: &str) -> Self {
        match ext.trim_start_matches('.').to_ascii_lowercase().as_str() {
            "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "zst" | "tgz" | "par2" | "rev" => {
                Self::Archive
            }
            "mp4" | "mkv" | "webm" | "avi" | "mov" | "m4v" | "ts" | "flv" => Self::Video,
            "mp3" | "flac" | "ogg" | "opus" | "wav" | "m4a" | "aac" => Self::Audio,
            "jpg" | "jpeg" | "png" | "gif" | "webp" | "avif" | "bmp" | "svg" => Self::Image,
            "pdf" | "epub" | "txt" | "doc" | "docx" | "odt" | "md" | "csv" => Self::Document,
            _ => Self::Other,
        }
    }
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum LinkOrigin {
    Clipboard,
    #[default]
    ManualPaste,
    Import,
    Browser,
    Manual,
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum AvailabilityStatus {
    #[default]
    Unknown,
    Online,
    Offline,
    TemporaryError,
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum DuplicateStatus {
    #[default]
    None,
    InInbox,
    InQueue,
    InHistory,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "bytes", rename_all = "snake_case")]
pub enum SizeInfo {
    #[default]
    Unknown,
    Estimated(u64),
    Verified(u64),
}

impl SizeInfo {
    #[must_use]
    pub const fn known_bytes(self) -> Option<u64> {
        match self {
            Self::Unknown => None,
            Self::Estimated(n) | Self::Verified(n) => Some(n),
        }
    }

    #[must_use]
    pub const fn is_estimated(self) -> bool {
        matches!(self, Self::Estimated(_))
    }

    #[must_use]
    pub const fn is_verified(self) -> bool {
        matches!(self, Self::Verified(_))
    }
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    Lowest = -3,
    Lower = -2,
    Low = -1,
    #[default]
    Default = 0,
    High = 1,
    Higher = 2,
    Highest = 3,
}

impl Priority {
    #[must_use]
    pub const fn as_i32(self) -> i32 {
        self as i32
    }

    #[must_use]
    pub const fn from_i32(value: i32) -> Self {
        match value {
            ..=-3 => Self::Lowest,
            -2 => Self::Lower,
            -1 => Self::Low,
            0 => Self::Default,
            1 => Self::High,
            2 => Self::Higher,
            3.. => Self::Highest,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtractionPref {
    #[default]
    Inherit,
    Enable,
    Disable,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "preset", content = "spec", rename_all = "snake_case")]
pub enum MediaPreset {
    Best,
    Max1080p,
    Max720p,
    AudioOnly,
    Custom(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaMetadata {
    pub resolution_height: Option<u32>,
    pub duration_secs: Option<u64>,
    pub creator: Option<String>,
    pub playlist: Option<String>,
    pub variant_key: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverrideField {
    PackageName,
    Folder,
    Filename,
    Priority,
    Enabled,
    Extraction,
    Comment,
    MediaPreset,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserOverrides {
    fields: BTreeSet<OverrideField>,
}

impl UserOverrides {
    pub fn mark(&mut self, field: OverrideField) {
        self.fields.insert(field);
    }

    #[must_use]
    pub fn contains(&self, field: OverrideField) -> bool {
        self.fields.contains(&field)
    }

    pub fn clear(&mut self, field: OverrideField) {
        self.fields.remove(&field);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrustState {
    #[default]
    Untrusted,
    Trusted,
    Malicious,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoConfirmMode {
    #[default]
    Disabled,
    ConfirmOnly,
    ConfirmAndStart,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectedLink {
    pub sanitized_url: String,
    pub normalized_key: String,
    pub host: String,
    pub provider: ProviderKind,
    pub provider_id: Option<String>,
    pub provider_folder: Option<String>,
    pub source_urls: Vec<String>,
    pub origin: LinkOrigin,
    pub filename: Option<String>,
    pub extension: Option<String>,
    pub size: SizeInfo,
    pub status: AvailabilityStatus,
    pub duplicate: DuplicateStatus,
    pub package_name: Option<String>,
    pub package_key: Option<String>,
    pub download_folder: Option<String>,
    pub priority: Priority,
    pub enabled: bool,
    pub trust: TrustState,
    pub auto_confirm: AutoConfirmMode,
    pub extraction: ExtractionPref,
    pub comment: Option<String>,
    pub media_preset: Option<MediaPreset>,
    pub media: MediaMetadata,
    pub properties: BTreeMap<String, String>,
    pub overrides: UserOverrides,
    pub restored_bypass_filter: Option<String>,
}

impl CollectedLink {
    pub fn from_url(url: &Url, origin: LinkOrigin) -> Result<Self, CollectionError> {
        let sanitized = sanitize_url(url)?;
        let provider = ProviderKind::detect(&sanitized);
        let host = sanitized
            .host_str()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let normalized_key = normalize_dedupe_key(&sanitized, provider, None, None);
        let guessed_name = url_leaf_filename(&sanitized);
        let extension = guessed_name.as_deref().and_then(extract_extension);
        Ok(Self {
            sanitized_url: sanitized.to_string(),
            normalized_key,
            host,
            provider,
            provider_id: extract_provider_id(&sanitized, provider),
            provider_folder: None,
            source_urls: vec![sanitized.to_string()],
            origin,
            filename: guessed_name,
            extension,
            size: SizeInfo::Unknown,
            status: AvailabilityStatus::Unknown,
            duplicate: DuplicateStatus::None,
            package_name: None,
            package_key: None,
            download_folder: None,
            priority: Priority::Default,
            enabled: true,
            trust: TrustState::Untrusted,
            auto_confirm: AutoConfirmMode::Disabled,
            extraction: ExtractionPref::Inherit,
            comment: None,
            media_preset: None,
            media: MediaMetadata::default(),
            properties: BTreeMap::new(),
            overrides: UserOverrides::default(),
            restored_bypass_filter: None,
        })
    }

    pub fn apply_provider_metadata(
        &mut self,
        provider_id: Option<String>,
        filename: Option<String>,
        folder: Option<String>,
        size: SizeInfo,
    ) {
        if let Some(id) = provider_id {
            self.provider_id = Some(id);
        }
        if let Some(name) = filename
            && validate_name(&name).is_ok()
            && !self.overrides.contains(OverrideField::Filename)
        {
            self.extension = extract_extension(&name);
            self.filename = Some(name);
        }
        if let Some(dir) = folder
            && validate_safe_folder(&dir).is_ok()
        {
            self.provider_folder = Some(dir.clone());
            if !self.overrides.contains(OverrideField::Folder) && self.download_folder.is_none() {
                self.download_folder = Some(dir);
            }
        }
        if size != SizeInfo::Unknown {
            self.size = size;
        }
        if let Ok(parsed) = Url::parse(&self.sanitized_url) {
            self.normalized_key = normalize_dedupe_key(
                &parsed,
                self.provider,
                self.provider_id.as_deref(),
                self.media.variant_key.as_deref(),
            );
        }
    }

    #[must_use]
    pub fn effective_category(&self) -> FileCategory {
        self.extension
            .as_deref()
            .or_else(|| self.filename.as_deref().and_then(extract_extension_ref))
            .map_or(FileCategory::Other, FileCategory::from_extension)
    }

    #[must_use]
    pub fn dedupe_key(&self) -> String {
        if let Some(variant) = &self.media.variant_key {
            format!("{}#variant:{variant}", self.normalized_key)
        } else {
            self.normalized_key.clone()
        }
    }
}

pub fn sanitize_url(url: &Url) -> Result<Url, CollectionError> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err(CollectionError::UnsafeUrl("unsupported scheme".into()));
    }
    if !url.has_host() {
        return Err(CollectionError::UnsafeUrl("missing host".into()));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(CollectionError::UnsafeUrl(
            "credentials in URL are forbidden".into(),
        ));
    }
    let mut cleaned = url.clone();
    cleaned.set_fragment(None);
    if !is_media_handoff_url(&cleaned) {
        cleaned.set_query(None);
    } else if cleaned.query().is_some() {
        let safe_pairs: Vec<(String, String)> = cleaned
            .query_pairs()
            .filter(|(k, _)| matches!(k.as_ref(), "v" | "list" | "index" | "t"))
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        cleaned.set_query(None);
        if !safe_pairs.is_empty() {
            let mut qp = cleaned.query_pairs_mut();
            for (k, v) in safe_pairs {
                qp.append_pair(&k, &v);
            }
        }
    }
    Ok(cleaned)
}

#[must_use]
pub fn normalize_dedupe_key(
    url: &Url,
    provider: ProviderKind,
    provider_id: Option<&str>,
    variant_key: Option<&str>,
) -> String {
    let base = if let Some(id) = provider_id {
        format!("{provider:?}:{id}").to_ascii_lowercase()
    } else {
        let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
        let host = host.strip_prefix("www.").unwrap_or(&host);
        let path = url.path().trim_end_matches('/');
        let query = url.query().map_or(String::new(), |q| format!("?{q}"));
        format!("{host}{path}{query}")
    };
    match variant_key {
        Some(variant) => format!("{base}|v:{variant}"),
        None => base,
    }
}

#[must_use]
pub fn extract_provider_id(url: &Url, provider: ProviderKind) -> Option<String> {
    let segments: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    match provider {
        ProviderKind::GoFile => segments.last().map(|s| format!("gofile:{s}")),
        ProviderKind::Bunkr => segments.last().map(|s| format!("bunkr:{s}")),
        ProviderKind::Pixeldrain => pixeldrain::link_id(url),
        ProviderKind::Filester => {
            filester::link_id(url).or_else(|| segments.last().map(|s| format!("filester:{s}")))
        }
        ProviderKind::Cyberfile => cyberfile::link_id(url),
        ProviderKind::Media => {
            for (k, v) in url.query_pairs() {
                if k == "v" && !v.is_empty() {
                    return Some(format!("media:{v}"));
                }
            }
            segments.last().map(|s| format!("media:{s}"))
        }
        ProviderKind::Direct => None,
    }
}

#[must_use]
pub fn extract_extension(filename: &str) -> Option<String> {
    extract_extension_ref(filename).map(str::to_ascii_lowercase)
}

#[must_use]
pub fn extract_extension_ref(filename: &str) -> Option<&str> {
    let (_, ext) = filename.rsplit_once('.')?;
    if !ext.is_empty() && ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
        Some(ext)
    } else {
        None
    }
}

#[must_use]
pub fn filename_without_extension(filename: &str) -> &str {
    match filename.rsplit_once('.') {
        Some((stem, ext))
            if !stem.is_empty()
                && !ext.is_empty()
                && ext.bytes().all(|b| b.is_ascii_alphanumeric()) =>
        {
            stem
        }
        _ => filename,
    }
}

fn url_leaf_filename(url: &Url) -> Option<String> {
    let leaf = url.path_segments()?.next_back()?;
    if leaf.is_empty() || leaf.starts_with(['.', '-']) || !leaf.contains('.') {
        return None;
    }
    let decoded = percent_encoding::percent_decode_str(leaf)
        .decode_utf8()
        .ok()?
        .into_owned();
    validate_name(&decoded).ok()?;
    Some(decoded)
}

pub fn validate_safe_folder(folder: &str) -> Result<(), CollectionError> {
    let trimmed = folder.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err(CollectionError::InvalidPath(folder.to_owned()));
    }
    let path = Path::new(trimmed);
    for component in path.components() {
        if matches!(component, Component::ParentDir) {
            return Err(CollectionError::InvalidPath(folder.to_owned()));
        }
    }
    Ok(())
}

pub fn validate_safe_filename(name: &str) -> Result<(), CollectionError> {
    validate_name(name).map_err(|_| CollectionError::InvalidFilename(name.to_owned()))
}
