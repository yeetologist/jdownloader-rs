mod eval;
mod profile;
mod store;

pub use eval::{DueRun, evaluate_entry, next_run_at};
pub use profile::{
    ProfileError, SPEED_PROFILES_FILE, SPEED_PROFILES_VERSION, SpeedProfile, SpeedProfileFile,
    find_profile, load_profiles,
};
pub use store::ScheduleStore;

use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    sync::{Arc, RwLock},
};

pub const GRACE_SECS: i64 = 60;

pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

#[derive(Clone, Debug)]
pub struct ManualClock {
    current: Arc<RwLock<DateTime<Utc>>>,
}

impl ManualClock {
    #[must_use]
    pub fn new(start: DateTime<Utc>) -> Self {
        Self {
            current: Arc::new(RwLock::new(start)),
        }
    }

    pub fn set(&self, instant: DateTime<Utc>) {
        if let Ok(mut guard) = self.current.write() {
            *guard = instant;
        }
    }

    pub fn advance(&self, delta: chrono::Duration) {
        if let Ok(mut guard) = self.current.write() {
            *guard += delta;
        }
    }
}

impl Clock for ManualClock {
    fn now(&self) -> DateTime<Utc> {
        self.current
            .read()
            .map_or_else(|_| Utc::now(), |guard| *guard)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Weekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl Weekday {
    #[must_use]
    pub const fn from_chrono(day: chrono::Weekday) -> Self {
        match day {
            chrono::Weekday::Mon => Self::Monday,
            chrono::Weekday::Tue => Self::Tuesday,
            chrono::Weekday::Wed => Self::Wednesday,
            chrono::Weekday::Thu => Self::Thursday,
            chrono::Weekday::Fri => Self::Friday,
            chrono::Weekday::Sat => Self::Saturday,
            chrono::Weekday::Sun => Self::Sunday,
        }
    }

    #[must_use]
    pub fn parse_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "mon" | "monday" => Some(Self::Monday),
            "tue" | "tues" | "tuesday" => Some(Self::Tuesday),
            "wed" | "wednesday" => Some(Self::Wednesday),
            "thu" | "thur" | "thurs" | "thursday" => Some(Self::Thursday),
            "fri" | "friday" => Some(Self::Friday),
            "sat" | "saturday" => Some(Self::Saturday),
            "sun" | "sunday" => Some(Self::Sunday),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Trigger {
    Once {
        at_utc: DateTime<Utc>,
    },
    Daily {
        hour: u8,
        minute: u8,
    },
    Weekly {
        days: Vec<Weekday>,
        hour: u8,
        minute: u8,
    },
    Interval {
        start_utc: DateTime<Utc>,
        every_secs: u64,
    },
    Startup,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DstGapPolicy {
    #[default]
    NextValid,
    Skip,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DstAmbiguousPolicy {
    #[default]
    Earliest,
    Latest,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct DstPolicy {
    pub gap: DstGapPolicy,
    pub ambiguous: DstAmbiguousPolicy,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ActiveWindow {
    pub start_hour: u8,
    pub start_minute: u8,
    pub end_hour: u8,
    pub end_minute: u8,
    #[serde(default)]
    pub days: Option<Vec<Weekday>>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MissedRunPolicy {
    #[default]
    Skip,
    RunOnceIfMissed {
        max_delay_secs: Option<u64>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ScheduleAction {
    StartQueue,
    PauseQueue,
    ResumeQueue,
    StopQueue,
    SetPackageState {
        package: String,
        enabled: bool,
    },
    SetSpeedLimit {
        bytes_per_second: u64,
        job_id: Option<u64>,
    },
    SetConcurrency {
        jobs: Option<u16>,
        per_host: Option<u16>,
        connections: Option<u16>,
    },
    Notify {
        title: String,
        message: String,
    },
    ApplySpeedProfile {
        profile_name: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ScheduleSpec {
    pub name: String,
    pub enabled: bool,
    pub trigger: Trigger,
    pub timezone: String,
    pub dst: DstPolicy,
    pub window: Option<ActiveWindow>,
    pub missed: MissedRunPolicy,
    pub action: ScheduleAction,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ScheduleEntry {
    pub id: u64,
    pub name: String,
    pub enabled: bool,
    pub trigger: Trigger,
    pub timezone: String,
    pub dst: DstPolicy,
    pub window: Option<ActiveWindow>,
    pub missed: MissedRunPolicy,
    pub action: ScheduleAction,
    pub created_at: DateTime<Utc>,
    pub last_evaluated_at: Option<DateTime<Utc>>,
    pub last_slot_key: Option<String>,
    pub last_run_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Dispatched,
    Succeeded,
    Failed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ScheduleRun {
    pub id: u64,
    pub schedule_id: u64,
    pub slot_key: String,
    pub scheduled_at: DateTime<Utc>,
    pub executed_at: DateTime<Utc>,
    pub boot_id: String,
    pub status: RunStatus,
    pub detail: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NotificationRecord {
    pub id: u64,
    pub schedule_id: u64,
    pub created_at: DateTime<Utc>,
    pub title: String,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DispatchOutcome {
    pub detail: String,
}

pub trait ActionDispatcher {
    fn dispatch(
        &mut self,
        entry: &ScheduleEntry,
        due: &DueRun,
    ) -> impl std::future::Future<Output = std::result::Result<DispatchOutcome, String>>;
}

#[derive(Debug, Eq, PartialEq)]
pub enum Error {
    InvalidPath,
    InvalidName,
    InvalidTimezone,
    InvalidTrigger,
    InvalidWindow,
    InvalidAction,
    NotFound,
    Corrupt,
    Database,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidPath => "expected a dedicated local schedule database file",
            Self::InvalidName => "schedule name must be non-empty and at most 128 bytes",
            Self::InvalidTimezone => "expected a valid IANA timezone name",
            Self::InvalidTrigger => "invalid schedule trigger parameters",
            Self::InvalidWindow => "invalid active window parameters",
            Self::InvalidAction => "invalid schedule action parameters",
            Self::NotFound => "schedule entry not found",
            Self::Corrupt => "corrupt schedule record",
            Self::Database => "schedule database operation failed",
        })
    }
}

impl std::error::Error for Error {}

impl From<turso::Error> for Error {
    fn from(_: turso::Error) -> Self {
        Self::Database
    }
}

pub type Result<T> = std::result::Result<T, Error>;

pub fn parse_timezone(name: &str) -> Result<Tz> {
    name.trim()
        .parse::<Tz>()
        .map_err(|_| Error::InvalidTimezone)
}

pub fn validate_spec(spec: &ScheduleSpec) -> Result<Tz> {
    let trimmed = spec.name.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return Err(Error::InvalidName);
    }
    let tz = parse_timezone(&spec.timezone)?;
    validate_trigger(&spec.trigger)?;
    if let Some(window) = &spec.window {
        validate_window(window)?;
    }
    validate_action(&spec.action)?;
    Ok(tz)
}

fn validate_trigger(trigger: &Trigger) -> Result<()> {
    match trigger {
        Trigger::Once { .. } | Trigger::Startup => Ok(()),
        Trigger::Daily { hour, minute } => {
            if *hour > 23 || *minute > 59 {
                return Err(Error::InvalidTrigger);
            }
            Ok(())
        }
        Trigger::Weekly { days, hour, minute } => {
            if days.is_empty() || *hour > 23 || *minute > 59 {
                return Err(Error::InvalidTrigger);
            }
            Ok(())
        }
        Trigger::Interval { every_secs, .. } => {
            if *every_secs == 0 || *every_secs > 365 * 86_400 {
                return Err(Error::InvalidTrigger);
            }
            Ok(())
        }
    }
}

fn validate_window(window: &ActiveWindow) -> Result<()> {
    if window.start_hour > 23
        || window.start_minute > 59
        || window.end_hour > 23
        || window.end_minute > 59
    {
        return Err(Error::InvalidWindow);
    }
    if window.start_hour == window.end_hour && window.start_minute == window.end_minute {
        return Err(Error::InvalidWindow);
    }
    if let Some(days) = &window.days
        && days.is_empty()
    {
        return Err(Error::InvalidWindow);
    }
    Ok(())
}

fn validate_action(action: &ScheduleAction) -> Result<()> {
    match action {
        ScheduleAction::StartQueue
        | ScheduleAction::PauseQueue
        | ScheduleAction::ResumeQueue
        | ScheduleAction::StopQueue
        | ScheduleAction::SetSpeedLimit { .. } => Ok(()),
        ScheduleAction::SetPackageState { package, .. } => {
            if package.trim().is_empty() || package.len() > 128 {
                return Err(Error::InvalidAction);
            }
            Ok(())
        }
        ScheduleAction::SetConcurrency {
            jobs,
            per_host,
            connections,
        } => {
            if jobs.is_none() && per_host.is_none() && connections.is_none() {
                return Err(Error::InvalidAction);
            }
            if jobs.is_some_and(|v| v == 0 || v > 64)
                || per_host.is_some_and(|v| v == 0 || v > 64)
                || connections.is_some_and(|v| v == 0 || v > 16)
            {
                return Err(Error::InvalidAction);
            }
            Ok(())
        }
        ScheduleAction::Notify { title, message } => {
            if title.trim().is_empty() || title.len() > 128 || message.len() > 1024 {
                return Err(Error::InvalidAction);
            }
            Ok(())
        }
        ScheduleAction::ApplySpeedProfile { profile_name } => {
            let trimmed = profile_name.trim();
            if trimmed.is_empty() || trimmed.len() > 128 || trimmed.chars().any(char::is_control) {
                return Err(Error::InvalidAction);
            }
            Ok(())
        }
    }
}
