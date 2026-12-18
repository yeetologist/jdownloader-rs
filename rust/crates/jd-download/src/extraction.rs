pub mod identity;
pub mod passwords;
pub mod run;
pub mod store;
pub mod template;
pub mod trash;

use std::{fmt, path::PathBuf, str::FromStr};

pub const MAX_CONCURRENCY: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Waiting,
    Queued,
    Running,
    Staged,
    Password,
    Done,
    Failed,
    Cancelled,
    Blocked,
}

impl Status {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Staged => "staged",
            Self::Password => "password",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Blocked => "blocked",
        }
    }

    #[must_use]
    pub const fn retryable(self) -> bool {
        matches!(self, Self::Failed | Self::Cancelled | Self::Password)
    }
}

impl FromStr for Status {
    type Err = store::Error;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Ok(match text {
            "waiting" => Self::Waiting,
            "queued" => Self::Queued,
            "running" => Self::Running,
            "staged" => Self::Staged,
            "password" => Self::Password,
            "done" => Self::Done,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            "blocked" => Self::Blocked,
            _ => return Err(store::Error::Corrupt),
        })
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cleanup {
    #[default]
    Keep,
    Trash,
    Delete,
}

impl Cleanup {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Keep => "keep",
            Self::Trash => "trash",
            Self::Delete => "delete",
        }
    }
}

impl FromStr for Cleanup {
    type Err = store::Error;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "keep" => Ok(Self::Keep),
            "trash" => Ok(Self::Trash),
            "delete" => Ok(Self::Delete),
            _ => Err(store::Error::InvalidSetting),
        }
    }
}

pub fn existing_from_str(text: &str) -> Result<crate::archive::Existing, store::Error> {
    use crate::archive::Existing;
    match text {
        "fail" => Ok(Existing::Fail),
        "skip" => Ok(Existing::Skip),
        "rename" => Ok(Existing::Rename),
        _ => Err(store::Error::InvalidSetting),
    }
}

#[must_use]
pub const fn existing_as_str(existing: crate::archive::Existing) -> &'static str {
    use crate::archive::Existing;
    match existing {
        Existing::Fail => "fail",
        Existing::Skip => "skip",
        Existing::Rename => "rename",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub concurrency: usize,
    pub cleanup: Cleanup,
    pub existing: crate::archive::Existing,
    pub template: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            concurrency: 1,
            cleanup: Cleanup::Keep,
            existing: crate::archive::Existing::Fail,
            template: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: u64,
    pub source: PathBuf,
    pub package: String,
    pub host: String,
    pub status: Status,
    pub detail: String,
    pub dest: Option<PathBuf>,
    pub stage: Option<PathBuf>,
    pub identity: Vec<identity::Volume>,
    pub attempts: u32,
    pub processed: u64,
    pub total: u64,
    pub cancel: bool,
}
