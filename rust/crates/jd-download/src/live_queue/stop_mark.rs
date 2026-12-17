use crate::checkpoint::JobId;
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const IP_BLOCKED_WINDOW: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum StopMark {
    #[default]
    None,
    Hidden,
    Job(JobId),
    Package(String),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum StopMarkInput {
    None,
    Random,
    Job(JobId),
    Package(String),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AttemptOutcome {
    IpBlocked { age: Duration },
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LinkStopCondition {
    Active,
    Disabled,
    Skipped,
    Finished,
    Removed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LinkStopState {
    pub condition: LinkStopCondition,
    pub last_attempt: Option<AttemptOutcome>,
}

impl LinkStopState {
    #[must_use]
    pub const fn active() -> Self {
        Self {
            condition: LinkStopCondition::Active,
            last_attempt: None,
        }
    }

    #[must_use]
    pub fn is_reached(self, check_removed: bool) -> bool {
        match self.condition {
            LinkStopCondition::Disabled
            | LinkStopCondition::Skipped
            | LinkStopCondition::Finished => return true,
            LinkStopCondition::Removed => {
                if check_removed {
                    return true;
                }
            }
            LinkStopCondition::Active => (),
        }
        if let Some(outcome) = self.last_attempt {
            return match outcome {
                AttemptOutcome::IpBlocked { age } => age >= IP_BLOCKED_WINDOW,
                AttemptOutcome::Other => true,
            };
        }
        false
    }
}

impl StopMark {
    #[must_use]
    pub const fn is_set(&self) -> bool {
        !matches!(self, Self::None)
    }

    pub fn set(&mut self, input: StopMarkInput, active_job: Option<JobId>) {
        *self = match input {
            StopMarkInput::None => Self::None,
            StopMarkInput::Random => active_job.map_or(Self::Hidden, Self::Job),
            StopMarkInput::Job(id) => Self::Job(id),
            StopMarkInput::Package(name) => Self::Package(name),
        };
    }

    pub fn toggle(&mut self, input: StopMarkInput, active_job: Option<JobId>) {
        let same = match (&*self, &input) {
            (Self::Job(a), StopMarkInput::Job(b)) => a == b,
            (Self::Package(a), StopMarkInput::Package(b)) => a == b,
            _ => false,
        };
        if matches!(input, StopMarkInput::None)
            || same
            || (matches!(input, StopMarkInput::Random) && self.is_set())
        {
            *self = Self::None;
        } else {
            self.set(input, active_job);
        }
    }

    #[must_use]
    pub fn is_marked_job(&self, job: JobId) -> bool {
        matches!(self, Self::Job(id) if *id == job)
    }

    #[must_use]
    pub fn is_marked_package<F>(&self, package: &str, job_package: F) -> bool
    where
        F: Fn(JobId) -> Option<String>,
    {
        match self {
            Self::None | Self::Hidden => false,
            Self::Package(name) => name == package,
            Self::Job(id) => job_package(*id).as_deref() == Some(package),
        }
    }

    #[must_use]
    pub fn is_reached<FJ, FP>(&self, job_state: FJ, package_jobs: FP) -> bool
    where
        FJ: Fn(JobId) -> Option<LinkStopState>,
        FP: Fn(&str) -> Option<Vec<LinkStopState>>,
    {
        match self {
            Self::None => false,
            Self::Hidden => true,
            Self::Job(id) => job_state(*id).is_none_or(|state| state.is_reached(true)),
            Self::Package(name) => package_jobs(name)
                .is_none_or(|states| states.into_iter().all(|state| state.is_reached(false))),
        }
    }

    pub fn on_job_removed(&mut self, job: JobId) {
        if matches!(self, Self::Job(id) if *id == job) {
            *self = Self::Hidden;
        }
    }

    pub fn on_package_removed(&mut self, package: &str) {
        if matches!(self, Self::Package(name) if name == package) {
            *self = Self::Hidden;
        }
    }

    #[must_use]
    pub fn carry_on_restart(&self, reached: bool) -> Self {
        if self.is_set() && !reached {
            self.clone()
        } else {
            Self::None
        }
    }

    #[must_use]
    pub fn encode(&self) -> String {
        match self {
            Self::None => "none".to_owned(),
            Self::Hidden => "hidden".to_owned(),
            Self::Job(id) => format!("job:{}", id.0),
            Self::Package(name) => format!("pkg:{name}"),
        }
    }

    #[must_use]
    pub fn decode(raw: &str) -> Option<Self> {
        if raw == "none" {
            Some(Self::None)
        } else if raw == "hidden" {
            Some(Self::Hidden)
        } else if let Some(rest) = raw.strip_prefix("job:") {
            rest.parse::<u64>().ok().map(|id| Self::Job(JobId(id)))
        } else {
            raw.strip_prefix("pkg:")
                .filter(|name| !name.is_empty())
                .map(|name| Self::Package(name.to_owned()))
        }
    }
}
