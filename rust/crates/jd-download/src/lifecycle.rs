use crate::checkpoint::JobId;
use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Transfer,
    Checkpoint,
    RetryExhausted,
    Verification,
    Publication,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    Queued,
    Running,
    Paused,
    RetryWait,
    Verifying,
    Publishing,
    Succeeded,
    Failed(Failure),
    Cancelled,
}

impl State {
    #[must_use]
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed(_) | Self::Cancelled)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct Attempt {
    id: JobId,
    generation: u64,
}

impl Attempt {
    #[must_use]
    pub fn id(self) -> JobId {
        self.id
    }

    #[must_use]
    pub fn generation(self) -> u64 {
        self.generation
    }

    #[must_use]
    pub fn event(self, update: Update) -> Event {
        Event::Callback(self, update)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Update {
    Progress(u64),
    Durable(u64),
    Retry,
    RetryReady,
    RetryExhausted,
    Verify,
    Verified,
    Published,
    TransferFailed,
    CheckpointFailed,
    VerificationFailed,
    PublicationFailed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Event {
    Start,
    Pause,
    Resume,
    Cancel,
    Callback(Attempt, Update),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Terminal(State),
    InvalidTransition { state: State, event: Event },
    WrongJob,
    StaleAttempt,
    GenerationExhausted,
    ProgressRegression,
    ExceedsTotal,
    DurableRegression,
    NotWritten,
    Incomplete,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Terminal(state) => write!(f, "job already ended in {state:?}"),
            Self::InvalidTransition { state, event } => {
                write!(f, "cannot apply {event:?} in {state:?}")
            }
            Self::WrongJob => f.write_str("callback belongs to another job"),
            Self::StaleAttempt => f.write_str("attempt is no longer current"),
            Self::GenerationExhausted => f.write_str("attempt generation exhausted"),
            Self::ProgressRegression => f.write_str("written prefix would decrease"),
            Self::ExceedsTotal => f.write_str("written prefix exceeds job length"),
            Self::DurableRegression => f.write_str("durable prefix would decrease"),
            Self::NotWritten => f.write_str("durable prefix exceeds written prefix"),
            Self::Incomplete => f.write_str("verification requires a complete durable prefix"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Debug)]
pub struct Job {
    latest: Attempt,
    total: u64,
    state: State,
    durable: u64,
    position: u64,
}

impl Job {
    #[must_use]
    pub fn new(id: JobId, total: u64) -> Self {
        Self {
            latest: Attempt { id, generation: 0 },
            total,
            state: State::Queued,
            durable: 0,
            position: 0,
        }
    }

    #[must_use]
    pub fn id(&self) -> JobId {
        self.latest.id
    }

    #[must_use]
    pub fn total(&self) -> u64 {
        self.total
    }

    #[must_use]
    pub fn state(&self) -> State {
        self.state
    }

    #[must_use]
    pub fn durable(&self) -> u64 {
        self.durable
    }

    #[must_use]
    pub fn position(&self) -> u64 {
        self.position
    }

    #[must_use]
    pub fn attempt(&self) -> Option<Attempt> {
        match self.state {
            State::Running | State::RetryWait | State::Verifying | State::Publishing => {
                Some(self.latest)
            }
            _ => None,
        }
    }

    pub fn apply(&mut self, event: Event) -> Result<State, Error> {
        use Event::Callback;
        use State::{
            Cancelled, Failed, Paused, Publishing, Queued, RetryWait, Running, Succeeded, Verifying,
        };

        if self.state.is_terminal() {
            return Err(Error::Terminal(self.state));
        }
        if let Callback(attempt, _) = event {
            if attempt.id != self.id() {
                return Err(Error::WrongJob);
            }
            if self.attempt() != Some(attempt) {
                return Err(Error::StaleAttempt);
            }
        }

        let next = match (self.state, event) {
            (Queued, Event::Start)
            | (Paused, Event::Resume)
            | (RetryWait, Callback(_, Update::RetryReady)) => {
                self.latest.generation = self
                    .latest
                    .generation
                    .checked_add(1)
                    .ok_or(Error::GenerationExhausted)?;
                Running
            }
            (Running, Event::Pause) => Paused,
            (state, Event::Cancel) if state != Publishing => Cancelled,
            (Running, Callback(_, Update::Progress(position))) => {
                if position < self.position {
                    return Err(Error::ProgressRegression);
                }
                if position > self.total {
                    return Err(Error::ExceedsTotal);
                }
                self.position = position;
                Running
            }
            (Running, Callback(_, Update::Durable(prefix))) => {
                if prefix < self.durable {
                    return Err(Error::DurableRegression);
                }
                if prefix > self.position {
                    return Err(Error::NotWritten);
                }
                self.durable = prefix;
                Running
            }
            (Running, Callback(_, Update::Retry)) => RetryWait,
            (Running, Callback(_, Update::Verify)) => {
                if self.durable != self.total {
                    return Err(Error::Incomplete);
                }
                Verifying
            }
            (Verifying, Callback(_, Update::Verified)) => Publishing,
            (Publishing, Callback(_, Update::Published)) => Succeeded,
            (Running, Callback(_, Update::TransferFailed)) => Failed(Failure::Transfer),
            (Running, Callback(_, Update::CheckpointFailed)) => Failed(Failure::Checkpoint),
            (RetryWait, Callback(_, Update::RetryExhausted)) => Failed(Failure::RetryExhausted),
            (Verifying, Callback(_, Update::VerificationFailed)) => Failed(Failure::Verification),
            (Publishing, Callback(_, Update::PublicationFailed)) => Failed(Failure::Publication),
            (state, _) => return Err(Error::InvalidTransition { state, event }),
        };
        if next != Running {
            self.position = self.durable;
        }
        self.state = next;
        Ok(next)
    }
}
