mod parse;
mod store;

pub use parse::{FileFormat, parse_content};
pub use store::WatchStore;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{fmt, path::PathBuf};

pub const DEFAULT_STABILITY_SECS: u64 = 2;
pub const DEFAULT_MAX_FILE_BYTES: u64 = 1024 * 1024;
pub const HARD_MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
pub const DEFAULT_MAX_ENTRIES: usize = 1000;
pub const HARD_MAX_ENTRIES: usize = 10_000;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriState {
    #[default]
    Unset,
    True,
    False,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobPriority {
    Highest,
    Higher,
    High,
    #[default]
    Default,
    Low,
    Lower,
    Lowest,
}

impl JobPriority {
    #[must_use]
    pub const fn as_i32(self) -> i32 {
        match self {
            Self::Highest => 3,
            Self::Higher => 2,
            Self::High => 1,
            Self::Default => 0,
            Self::Low => -1,
            Self::Lower => -2,
            Self::Lowest => -3,
        }
    }

    #[must_use]
    pub fn parse_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "HIGHEST" => Some(Self::Highest),
            "HIGHER" => Some(Self::Higher),
            "HIGH" => Some(Self::High),
            "DEFAULT" => Some(Self::Default),
            "LOW" => Some(Self::Low),
            "LOWER" => Some(Self::Lower),
            "LOWEST" => Some(Self::Lowest),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UnsupportedOption {
    pub key: String,
    pub value: String,
    pub reason: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ImportJob {
    pub urls: Vec<String>,
    pub package_name: Option<String>,
    pub download_folder: Option<PathBuf>,
    pub filename: Option<String>,
    pub chunks: Option<u16>,
    pub priority: Option<JobPriority>,
    pub enabled: TriState,
    pub auto_start: TriState,
    pub auto_confirm: TriState,
    pub forced_start: TriState,
    pub comment: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParsedFile {
    pub format: FileFormat,
    pub jobs: Vec<ImportJob>,
    pub unsupported: Vec<UnsupportedOption>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportMode {
    #[default]
    LinkGrabber,
    DirectQueue,
}

impl ImportMode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LinkGrabber => "linkgrabber",
            Self::DirectQueue => "direct_queue",
        }
    }

    #[must_use]
    pub fn parse_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "linkgrabber" | "link-grabber" | "link_grabber" | "stage" => Some(Self::LinkGrabber),
            "direct" | "direct-queue" | "direct_queue" | "queue" => Some(Self::DirectQueue),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StagedDestination {
    pub url: String,
    pub root_id: u64,
    pub destination_dir: Option<PathBuf>,
    pub package_name: Option<String>,
    pub priority: Option<i32>,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WatchRootSpec {
    pub path: PathBuf,
    pub enabled: bool,
    pub processed_dir: Option<PathBuf>,
    pub destination_dir: Option<PathBuf>,
    pub import_mode: ImportMode,
    pub stability_secs: u64,
    pub max_file_bytes: u64,
    pub max_entries: usize,
}

impl WatchRootSpec {
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            enabled: true,
            processed_dir: None,
            destination_dir: None,
            import_mode: ImportMode::LinkGrabber,
            stability_secs: DEFAULT_STABILITY_SECS,
            max_file_bytes: DEFAULT_MAX_FILE_BYTES,
            max_entries: DEFAULT_MAX_ENTRIES,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WatchRoot {
    pub id: u64,
    pub path: PathBuf,
    pub enabled: bool,
    pub processed_dir: Option<PathBuf>,
    pub destination_dir: Option<PathBuf>,
    pub import_mode: ImportMode,
    pub stability_secs: u64,
    pub max_file_bytes: u64,
    pub max_entries: usize,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportStatus {
    Imported,
    Rejected,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ImportRecord {
    pub id: u64,
    pub root_id: u64,
    pub source_path: PathBuf,
    pub content_sha256: String,
    pub status: ImportStatus,
    pub imported_count: usize,
    pub skipped_duplicates: usize,
    pub unsupported: Vec<UnsupportedOption>,
    pub diagnostics: String,
    pub processed_path: Option<PathBuf>,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ImportOutcome {
    pub imported_count: usize,
    pub skipped_duplicates: usize,
    pub diagnostics: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ScanReport {
    pub imported: Vec<ImportRecord>,
    pub rejected: Vec<ImportRecord>,
    pub deduplicated: usize,
    pub pending_stability: usize,
}

pub trait JobImporter {
    fn import_jobs(
        &mut self,
        root: &WatchRoot,
        source_path: &std::path::Path,
        jobs: &[ImportJob],
    ) -> impl std::future::Future<Output = std::result::Result<ImportOutcome, String>>;
}

#[derive(Debug, Eq, PartialEq)]
pub enum Error {
    InvalidPath,
    SymlinkRejected,
    SelfLoopRejected,
    InvalidLimits,
    DuplicateRoot,
    NotFound,
    UnsupportedFormat,
    FileTooLarge,
    TooManyEntries,
    ParseFailed(String),
    Corrupt,
    Database,
    Io(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath => f.write_str("expected an explicit local non-symlink directory"),
            Self::SymlinkRejected => f.write_str("symlink paths are rejected by folder watch"),
            Self::SelfLoopRejected => {
                f.write_str("watch destination or processed directory overlaps watch root")
            }
            Self::InvalidLimits => f.write_str("folder watch size or entry limits out of bounds"),
            Self::DuplicateRoot => f.write_str("watch root is already configured"),
            Self::NotFound => f.write_str("watch root not found"),
            Self::UnsupportedFormat => f.write_str("unsupported file format"),
            Self::FileTooLarge => f.write_str("watch input file exceeds configured byte limit"),
            Self::TooManyEntries => f.write_str("watch input exceeds configured entry limit"),
            Self::ParseFailed(msg) => write!(f, "watch input parse error: {msg}"),
            Self::Corrupt => f.write_str("corrupt folder watch database record"),
            Self::Database => f.write_str("folder watch database operation failed"),
            Self::Io(msg) => write!(f, "folder watch I/O error: {msg}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<turso::Error> for Error {
    fn from(_: turso::Error) -> Self {
        Self::Database
    }
}

pub type Result<T> = std::result::Result<T, Error>;
