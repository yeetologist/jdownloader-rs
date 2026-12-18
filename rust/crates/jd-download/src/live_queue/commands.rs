use super::{Priority, StopMarkInput};
use crate::checkpoint::JobId;
use serde::{Deserialize, Serialize};
use std::{fmt, path::PathBuf};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum MoveOp {
    Up,
    Down,
    Top,
    Bottom,
    Before(JobId),
    After(JobId),
    ToIndex(usize),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum PackageMoveOp {
    Up,
    Down,
    Top,
    Bottom,
    Before(String),
    After(String),
    ToIndex(usize),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LimitsPatch {
    pub bandwidth: Option<u64>,
    pub bandwidth_enabled: Option<bool>,
    pub pause_speed: Option<u64>,
    pub max_jobs: Option<u16>,
    pub max_per_host: Option<u16>,
    pub max_connections: Option<u16>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum QueueCommand {
    GlobalStart,
    GlobalPause,
    GlobalResume,
    GlobalGracefulStop,
    GlobalSafeStop,
    ForceStart {
        jobs: Vec<JobId>,
    },
    RetryFailed {
        jobs: Vec<JobId>,
    },
    ResetJobs {
        jobs: Vec<JobId>,
        confirmed: bool,
    },
    PauseJobs {
        jobs: Vec<JobId>,
    },
    ResumeJobs {
        jobs: Vec<JobId>,
    },
    CancelJobs {
        jobs: Vec<JobId>,
    },
    ForgetJobs {
        jobs: Vec<JobId>,
    },
    DeleteJobs {
        jobs: Vec<JobId>,
        confirmed: bool,
    },
    SetPriority {
        jobs: Vec<JobId>,
        priority: Priority,
    },
    SetPackagePriority {
        package: String,
        priority: Priority,
    },
    SetEnabled {
        jobs: Vec<JobId>,
        enabled: bool,
    },
    SetSkipped {
        jobs: Vec<JobId>,
        skipped: bool,
    },
    MoveJobs {
        jobs: Vec<JobId>,
        op: MoveOp,
    },
    MovePackages {
        packages: Vec<String>,
        op: PackageMoveOp,
    },
    MoveJobsToPackage {
        jobs: Vec<JobId>,
        target: String,
    },
    MergePackages {
        sources: Vec<String>,
        target: String,
    },
    SplitPackage {
        source: String,
        jobs: Vec<JobId>,
        new_package: String,
    },
    EditWaitingJob {
        job: JobId,
        new_name: Option<String>,
        new_dir: Option<PathBuf>,
    },
    SetStopMark {
        input: StopMarkInput,
    },
    ToggleStopMark {
        input: StopMarkInput,
    },
    SetLimits {
        patch: LimitsPatch,
    },
    AddLiveJob {
        url: String,
        output: PathBuf,
        package: String,
        priority: Priority,
    },
}

impl QueueCommand {
    #[must_use]
    pub const fn kind_name(&self) -> &'static str {
        match self {
            Self::GlobalStart => "global_start",
            Self::GlobalPause => "global_pause",
            Self::GlobalResume => "global_resume",
            Self::GlobalGracefulStop => "global_graceful_stop",
            Self::GlobalSafeStop => "global_safe_stop",
            Self::ForceStart { .. } => "force_start",
            Self::RetryFailed { .. } => "retry_failed",
            Self::ResetJobs { .. } => "reset_jobs",
            Self::PauseJobs { .. } => "pause_jobs",
            Self::ResumeJobs { .. } => "resume_jobs",
            Self::CancelJobs { .. } => "cancel_jobs",
            Self::ForgetJobs { .. } => "forget_jobs",
            Self::DeleteJobs { .. } => "delete_jobs",
            Self::SetPriority { .. } => "set_priority",
            Self::SetPackagePriority { .. } => "set_package_priority",
            Self::SetEnabled { .. } => "set_enabled",
            Self::SetSkipped { .. } => "set_skipped",
            Self::MoveJobs { .. } => "move_jobs",
            Self::MovePackages { .. } => "move_packages",
            Self::MoveJobsToPackage { .. } => "move_jobs_to_package",
            Self::MergePackages { .. } => "merge_packages",
            Self::SplitPackage { .. } => "split_package",
            Self::EditWaitingJob { .. } => "edit_waiting_job",
            Self::SetStopMark { .. } => "set_stop_mark",
            Self::ToggleStopMark { .. } => "toggle_stop_mark",
            Self::SetLimits { .. } => "set_limits",
            Self::AddLiveJob { .. } => "add_live_job",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum CommandState {
    Pending = 0,
    Applied = 1,
    Rejected = 2,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StoredCommand {
    pub seq: i64,
    pub command: QueueCommand,
    pub state: CommandState,
    pub error: Option<String>,
    pub created_ms: i64,
    pub applied_ms: Option<i64>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StoredEvent {
    pub seq: i64,
    pub command_seq: Option<i64>,
    pub kind: String,
    pub payload: String,
    pub created_ms: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JobOrderEntry {
    pub job: JobId,
    pub package: String,
    pub position: i64,
    pub priority: Priority,
    pub enabled: bool,
    pub skipped: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageOrderEntry {
    pub name: String,
    pub position: i64,
}

#[derive(Debug, Eq, PartialEq)]
pub enum Error {
    InvalidPath,
    InvalidName,
    InvalidFileName,
    InvalidDestination,
    DestinationExists,
    Duplicate,
    Missing,
    ActiveJobRelocationForbidden,
    ActiveJobDeleteForbidden,
    ConfirmationRequired,
    ForceBlocked(super::ForceBlockReason),
    CooldownActive,
    Serialization,
    Corrupt,
    Catalog(crate::catalog::Error),
    Packages(crate::packages::Error),
    Io(String),
    Database,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath => f.write_str("invalid live queue store path"),
            Self::InvalidName => f.write_str("invalid package name"),
            Self::InvalidFileName => f.write_str("invalid file name"),
            Self::InvalidDestination => f.write_str("invalid destination path"),
            Self::DestinationExists => f.write_str("destination file already exists"),
            Self::Duplicate => f.write_str("duplicate queue entry or destination"),
            Self::Missing => f.write_str("queue entry or package not found"),
            Self::ActiveJobRelocationForbidden => {
                f.write_str("cannot rename or relocate an active running job")
            }
            Self::ActiveJobDeleteForbidden => {
                f.write_str("cannot delete or forget an active running job")
            }
            Self::ConfirmationRequired => f.write_str("explicit confirmation is required"),
            Self::ForceBlocked(reason) => write!(f, "force start blocked: {reason:?}"),
            Self::CooldownActive => f.write_str("host or job cooldown is active"),
            Self::Serialization => f.write_str("command serialization failed"),
            Self::Corrupt => f.write_str("corrupt live queue state"),
            Self::Catalog(err) => write!(f, "catalog error: {err}"),
            Self::Packages(err) => write!(f, "packages error: {err}"),
            Self::Io(msg) => write!(f, "io error: {msg}"),
            Self::Database => f.write_str("live queue database operation failed"),
        }
    }
}

impl std::error::Error for Error {}

impl From<turso::Error> for Error {
    fn from(_: turso::Error) -> Self {
        Self::Database
    }
}

impl From<crate::catalog::Error> for Error {
    fn from(value: crate::catalog::Error) -> Self {
        Self::Catalog(value)
    }
}

impl From<crate::packages::Error> for Error {
    fn from(value: crate::packages::Error) -> Self {
        Self::Packages(value)
    }
}

impl From<std::io::Error> for Error {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
