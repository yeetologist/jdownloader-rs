use crate::{checkpoint::JobId, integrity::Digest};
use std::{fmt, io, path::PathBuf, str::FromStr};

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct GroupId(pub u64);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GroupingOrigin {
    Automatic,
    Manual,
}

impl GroupingOrigin {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Automatic => "automatic",
            Self::Manual => "manual",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, Error> {
        match raw {
            "automatic" => Ok(Self::Automatic),
            "manual" => Ok(Self::Manual),
            _ => Err(Error::Corrupt),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EquivalenceReason {
    ProviderMirrorId,
    VerifiedDigest,
    Manual,
}

impl EquivalenceReason {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ProviderMirrorId => "provider_mirror_id",
            Self::VerifiedDigest => "verified_digest",
            Self::Manual => "manual",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, Error> {
        match raw {
            "provider_mirror_id" => Ok(Self::ProviderMirrorId),
            "verified_digest" => Ok(Self::VerifiedDigest),
            "manual" => Ok(Self::Manual),
            _ => Err(Error::Corrupt),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Relationship {
    UrlAlias,
    Mirror,
    Distinct,
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum HashKind {
    Sha512,
    Sha384,
    Sha256,
    Sha1,
    Md5,
    Crc32c,
    Crc32,
}

impl HashKind {
    #[must_use]
    pub const fn hex_len(self) -> usize {
        match self {
            Self::Sha512 => 128,
            Self::Sha384 => 96,
            Self::Sha256 => 64,
            Self::Sha1 => 40,
            Self::Md5 => 32,
            Self::Crc32c | Self::Crc32 => 8,
        }
    }

    #[must_use]
    pub const fn is_cryptographic(self) -> bool {
        matches!(
            self,
            Self::Sha512 | Self::Sha384 | Self::Sha256 | Self::Sha1 | Self::Md5
        )
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sha512 => "sha512",
            Self::Sha384 => "sha384",
            Self::Sha256 => "sha256",
            Self::Sha1 => "sha1",
            Self::Md5 => "md5",
            Self::Crc32c => "crc32c",
            Self::Crc32 => "crc32",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, Error> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "sha512" | "sha-512" => Ok(Self::Sha512),
            "sha384" | "sha-384" => Ok(Self::Sha384),
            "sha256" | "sha-256" => Ok(Self::Sha256),
            "sha1" | "sha-1" => Ok(Self::Sha1),
            "md5" => Ok(Self::Md5),
            "crc32c" => Ok(Self::Crc32c),
            "crc32" => Ok(Self::Crc32),
            _ => Err(Error::InvalidHash),
        }
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct MirrorHash {
    pub kind: HashKind,
    pub hex: String,
}

impl MirrorHash {
    pub fn new(kind: HashKind, raw: &str) -> Result<Self, Error> {
        let trimmed = raw.trim();
        if trimmed.len() != kind.hex_len() || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::InvalidHash);
        }
        Ok(Self {
            kind,
            hex: trimmed.to_ascii_lowercase(),
        })
    }

    #[must_use]
    pub fn from_sha256(digest: Digest) -> Self {
        Self {
            kind: HashKind::Sha256,
            hex: digest.to_string(),
        }
    }

    #[must_use]
    pub fn to_sha256(&self) -> Option<Digest> {
        if self.kind != HashKind::Sha256 {
            return None;
        }
        Digest::from_str(&self.hex).ok()
    }

    #[must_use]
    pub fn is_stronger_than(&self, other: &Self) -> bool {
        self.kind < other.kind
    }

    pub fn parse_tagged(raw: &str) -> Result<Self, Error> {
        let Some((kind, value)) = raw.split_once(':') else {
            return Err(Error::InvalidHash);
        };
        Self::new(HashKind::parse(kind)?, value)
    }
}

impl fmt::Display for MirrorHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.kind.as_str(), self.hex)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceIdentity {
    pub url: String,
    pub package: Option<String>,
    pub filename: String,
    pub verified_size: Option<u64>,
    pub unverified_size: Option<u64>,
    pub hash: Option<MirrorHash>,
    pub provider_mirror_id: Option<String>,
    pub provider_flagged: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CandidateState {
    Queued,
    Active,
    MirrorLoading {
        active_job: JobId,
    },
    Paused,
    Cancelled,
    Cooldown {
        until_epoch_secs: u64,
        reason: String,
    },
    Unavailable,
    FailedPermanent {
        reason: String,
    },
    IntegrityMismatch {
        reason: String,
    },
    Completed,
    FinishedMirror {
        winner: JobId,
    },
}

impl CandidateState {
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Active => "active",
            Self::MirrorLoading { .. } => "mirror_loading",
            Self::Paused => "paused",
            Self::Cancelled => "cancelled",
            Self::Cooldown { .. } => "cooldown",
            Self::Unavailable => "unavailable",
            Self::FailedPermanent { .. } => "failed_permanent",
            Self::IntegrityMismatch { .. } => "integrity_mismatch",
            Self::Completed => "completed",
            Self::FinishedMirror { .. } => "finished_mirror",
        }
    }

    #[must_use]
    pub const fn is_finished(&self) -> bool {
        matches!(self, Self::Completed | Self::FinishedMirror { .. })
    }

    #[must_use]
    pub const fn is_terminal_failure(&self) -> bool {
        matches!(
            self,
            Self::Unavailable
                | Self::FailedPermanent { .. }
                | Self::IntegrityMismatch { .. }
                | Self::Cancelled
        )
    }

    #[must_use]
    pub const fn is_eligible_at(&self, now_epoch_secs: u64) -> bool {
        match self {
            Self::Queued => true,
            Self::Cooldown {
                until_epoch_secs, ..
            } => *until_epoch_secs <= now_epoch_secs,
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FailureKind {
    Transient { cooldown_secs: u64, reason: String },
    Unavailable { reason: String },
    Permanent { reason: String },
    IntegrityMismatch { reason: String },
    UserPaused,
    UserCancelled,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Member {
    pub job: JobId,
    pub group: GroupId,
    pub url: String,
    pub canonical_url: String,
    pub host: String,
    pub package: Option<String>,
    pub filename: String,
    pub verified_size: Option<u64>,
    pub hash: Option<MirrorHash>,
    pub provider_mirror_id: Option<String>,
    pub provider_flagged: bool,
    pub user_priority: i32,
    pub preferred: bool,
    pub state: CandidateState,
    pub attempts: u32,
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Group {
    pub id: GroupId,
    pub target_output: PathBuf,
    pub origin: GroupingOrigin,
    pub reason: EquivalenceReason,
    pub package: Option<String>,
    pub verified_size: Option<u64>,
    pub hash: Option<MirrorHash>,
    pub provider_mirror_id: Option<String>,
    pub winner: Option<JobId>,
    pub members: Vec<Member>,
}

impl Group {
    #[must_use]
    pub fn aggregate(&self) -> GroupAggregate {
        let mut finished = self.winner.is_some();
        let mut online = false;
        let mut all_unavailable = !self.members.is_empty();
        let mut enabled = false;
        let mut active_job = None;
        for member in &self.members {
            if member.state.is_finished() {
                finished = true;
            }
            if matches!(member.state, CandidateState::Active) {
                active_job = Some(member.job);
            }
            if !matches!(
                member.state,
                CandidateState::Unavailable
                    | CandidateState::FailedPermanent { .. }
                    | CandidateState::IntegrityMismatch { .. }
                    | CandidateState::Cancelled
            ) && !member.provider_flagged
            {
                online = true;
                all_unavailable = false;
            }
            if !matches!(
                member.state,
                CandidateState::Paused | CandidateState::Cancelled
            ) && !member.provider_flagged
            {
                enabled = true;
            }
        }
        let availability = if online {
            Availability::Online
        } else if all_unavailable {
            Availability::Offline
        } else {
            Availability::Unknown
        };
        GroupAggregate {
            finished,
            availability,
            enabled,
            total_bytes: self.verified_size,
            member_count: self.members.len(),
            active_job,
            winner: self.winner,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Availability {
    Online,
    Offline,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GroupAggregate {
    pub finished: bool,
    pub availability: Availability,
    pub enabled: bool,
    pub total_bytes: Option<u64>,
    pub member_count: usize,
    pub active_job: Option<JobId>,
    pub winner: Option<JobId>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MirrorHistoryEntry {
    pub sequence: u64,
    pub group: GroupId,
    pub job: JobId,
    pub event: String,
    pub detail: Option<String>,
    pub recorded_at: u64,
}

#[derive(Debug)]
pub enum Error {
    InvalidPath,
    InvalidSchema,
    UnsupportedVersion(i64),
    InvalidUrl,
    InvalidOutput,
    InvalidHash,
    ProviderFlagged,
    ConflictingSize,
    ConflictingHash,
    InsufficientIdentity,
    UrlAliasDuplicate,
    GroupNotFound,
    MemberNotFound,
    AlreadyActive,
    AlreadyCompleted,
    DuplicateMember,
    Corrupt,
    Database(turso::Error),
    File(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath => f.write_str("expected a dedicated local mirror database file"),
            Self::InvalidSchema => f.write_str("unexpected mirror database schema"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported mirror schema version {v}"),
            Self::InvalidUrl => f.write_str("expected HTTP(S) URL without credentials or fragment"),
            Self::InvalidOutput => f.write_str("expected an absolute output file path"),
            Self::InvalidHash => f.write_str("invalid mirror hash format or length"),
            Self::ProviderFlagged => {
                f.write_str("source is flagged by provider and cannot be grouped or dispatched")
            }
            Self::ConflictingSize => {
                f.write_str("verified file sizes conflict; sources are not mirrors")
            }
            Self::ConflictingHash => {
                f.write_str("comparable hashes conflict; sources are not mirrors")
            }
            Self::InsufficientIdentity => f.write_str(
                "insufficient verified identity for automatic mirror grouping; use manual grouping",
            ),
            Self::UrlAliasDuplicate => {
                f.write_str("source URL is a canonical alias of an existing mirror member")
            }
            Self::GroupNotFound => f.write_str("mirror group not found"),
            Self::MemberNotFound => f.write_str("mirror member not found"),
            Self::AlreadyActive => f.write_str("mirror group already has an active candidate"),
            Self::AlreadyCompleted => f.write_str("mirror group has already completed"),
            Self::DuplicateMember => f.write_str("job is already registered in a mirror group"),
            Self::Corrupt => f.write_str("invalid stored mirror state"),
            Self::Database(_) => f.write_str("mirror database operation failed"),
            Self::File(_) => f.write_str("mirror file access failed"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Database(e) => Some(e),
            Self::File(e) => Some(e),
            _ => None,
        }
    }
}

impl From<turso::Error> for Error {
    fn from(error: turso::Error) -> Self {
        Self::Database(error)
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::File(error)
    }
}
