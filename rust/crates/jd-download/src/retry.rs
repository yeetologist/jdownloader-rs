use http::{HeaderMap, StatusCode, header::RETRY_AFTER};
use jd_form::cancel::CancelToken;
use sha2::{Digest, Sha256};
use std::{
    fmt,
    io::ErrorKind,
    time::{Duration, SystemTime},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Transport {
    Io(ErrorKind),
    TemporaryDns,
    Tls,
    Protocol,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Local {
    Io(ErrorKind),
    Integrity,
    Checkpoint,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RetryAfter {
    Absent,
    Invalid,
    Overflow,
    Delay(Duration),
}

pub(crate) fn response_delay(response: &crate::probe::Response) -> Option<u64> {
    if response.status().is_client_error() || response.status().is_server_error() {
        retry_seconds(response.headers())
    } else {
        None
    }
}

pub(crate) fn retry_seconds(headers: &HeaderMap) -> Option<u64> {
    match RetryAfter::parse(headers, SystemTime::now()) {
        RetryAfter::Overflow => Some(u64::MAX),
        RetryAfter::Delay(delay) => Some(
            delay
                .as_secs()
                .saturating_add(u64::from(delay.subsec_nanos() != 0))
                .max(1),
        ),
        _ => None,
    }
}

impl RetryAfter {
    #[must_use]
    pub fn parse(headers: &HeaderMap, received: SystemTime) -> Self {
        let mut values = headers.get_all(RETRY_AFTER).iter();
        let Some(value) = values.next() else {
            return Self::Absent;
        };
        if values.next().is_some() {
            return Self::Invalid;
        }
        let Ok(raw) = value.to_str() else {
            return Self::Invalid;
        };
        let text = raw.trim_matches([' ', '\t']);
        if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) {
            return text.parse().map_or(Self::Overflow, |secs| {
                Self::Delay(Duration::from_secs(secs))
            });
        }
        httpdate::parse_http_date(text).map_or(Self::Invalid, |date| {
            Self::Delay(date.duration_since(received).unwrap_or_default())
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Transport(Transport),
    Http {
        status: StatusCode,
        retry_after: RetryAfter,
    },
    Local(Local),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Disposition {
    Retryable,
    Terminal,
}

impl Failure {
    #[must_use]
    pub fn http(status: StatusCode, headers: &HeaderMap, received: SystemTime) -> Self {
        Self::Http {
            status,
            retry_after: RetryAfter::parse(headers, received),
        }
    }

    #[must_use]
    pub fn disposition(self) -> Disposition {
        let transient = match self {
            Self::Http { status, .. } => {
                matches!(status.as_u16(), 408 | 425 | 429 | 500 | 502 | 503 | 504)
            }
            Self::Transport(
                Transport::TemporaryDns
                | Transport::Io(
                    ErrorKind::UnexpectedEof
                    | ErrorKind::ConnectionReset
                    | ErrorKind::ConnectionAborted
                    | ErrorKind::ConnectionRefused
                    | ErrorKind::BrokenPipe
                    | ErrorKind::NetworkUnreachable
                    | ErrorKind::HostUnreachable
                    | ErrorKind::NetworkDown,
                ),
            ) => true,
            Self::Transport(Transport::Io(kind)) | Self::Local(Local::Io(kind)) => matches!(
                kind,
                ErrorKind::TimedOut | ErrorKind::Interrupted | ErrorKind::WouldBlock
            ),
            Self::Local(_) | Self::Transport(_) => false,
        };
        if transient {
            Disposition::Retryable
        } else {
            Disposition::Terminal
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Policy {
    pub max_attempts: u32,
    pub max_elapsed: Duration,
    pub initial_delay: Duration,
    pub max_delay: Duration,
    pub jitter: bool,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            max_attempts: 5,
            max_elapsed: Duration::from_secs(120),
            initial_delay: Duration::from_millis(500),
            max_delay: Duration::from_secs(15),
            jitter: true,
        }
    }
}

fn jittered(bound: Duration, seed: u64, attempt: u32) -> Duration {
    let hash = Sha256::new()
        .chain_update(seed.to_le_bytes())
        .chain_update(attempt.to_le_bytes())
        .finalize();
    let fraction = u32::from_le_bytes([hash[0], hash[1], hash[2], hash[3]]);
    let reduction = (bound.as_nanos() * u128::from(fraction)) >> 33;
    bound.saturating_sub(Duration::from_nanos_u128(reduction))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stop {
    Cancelled,
    Terminal(Failure),
    Attempts,
    Deadline,
    Elapsed,
    TimeOverflow,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    Ready,
    Running,
    WaitingUntil(Duration),
    Succeeded,
    Stopped(Stop),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    ClockRegression,
    AlreadyRunning,
    NotRunning,
    TooEarly(Duration),
    Succeeded,
    Stopped(Stop),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ClockRegression => f.write_str("retry clock moved backwards"),
            Self::AlreadyRunning => f.write_str("attempt already running"),
            Self::NotRunning => f.write_str("no active attempt"),
            Self::TooEarly(left) => write!(f, "retry blocked for {left:?}"),
            Self::Succeeded => f.write_str("download already succeeded"),
            Self::Stopped(reason) => write!(f, "retry stopped: {reason:?}"),
        }
    }
}
impl std::error::Error for Error {}

pub struct Retry {
    policy: Policy,
    seed: u64,
    token: CancelToken,
    last: Duration,
    limit: Option<(Duration, Stop)>,
    attempts: u32,
    backoff: Duration,
    state: State,
}

impl Retry {
    #[must_use]
    pub fn new(seed: u64, token: CancelToken) -> Self {
        Self::with_policy(Policy::default(), seed, token, Duration::ZERO, None)
    }

    #[must_use]
    pub fn with_policy(
        policy: Policy,
        seed: u64,
        token: CancelToken,
        start: Duration,
        deadline: Option<Duration>,
    ) -> Self {
        let elapsed = start.checked_add(policy.max_elapsed);
        let limit = match (elapsed, deadline) {
            (Some(end), Some(at)) if end < at => Some((end, Stop::Elapsed)),
            (_, Some(at)) => Some((at, Stop::Deadline)),
            (end, None) => end.map(|at| (at, Stop::Elapsed)),
        };
        Self {
            policy,
            seed,
            token,
            last: start,
            limit,
            attempts: 0,
            backoff: policy.initial_delay.min(policy.max_delay),
            state: State::Ready,
        }
    }

    pub fn reset(&mut self, start: Duration, deadline: Option<Duration>, token: CancelToken) {
        *self = Self::with_policy(self.policy, self.seed, token, start, deadline);
    }

    #[must_use]
    pub fn state(&self) -> State {
        self.state
    }

    #[must_use]
    pub fn attempts(&self) -> u32 {
        self.attempts
    }

    fn stop(&mut self, reason: Stop) -> Error {
        self.state = State::Stopped(reason);
        Error::Stopped(reason)
    }

    fn budget(&mut self, now: Duration, delay: Duration) -> Result<(), Error> {
        if let Some((end, reason)) = self.limit
            && delay >= end.saturating_sub(now)
        {
            return Err(self.stop(reason));
        }
        Ok(())
    }

    pub fn check(&mut self, now: Duration) -> Result<(), Error> {
        match self.state {
            State::Stopped(reason) => return Err(Error::Stopped(reason)),
            State::Succeeded => return Err(Error::Succeeded),
            _ => (),
        }
        if self.token.is_cancelled() {
            return Err(self.stop(Stop::Cancelled));
        }
        if now < self.last {
            return Err(Error::ClockRegression);
        }
        self.last = now;
        self.budget(now, Duration::ZERO)
    }

    pub fn begin(&mut self, now: Duration) -> Result<u32, Error> {
        self.check(now)?;
        match self.state {
            State::Running => return Err(Error::AlreadyRunning),
            State::WaitingUntil(due) if now < due => {
                return Err(Error::TooEarly(due.saturating_sub(now)));
            }
            _ => (),
        }
        if self.attempts >= self.policy.max_attempts {
            return Err(self.stop(Stop::Attempts));
        }
        self.attempts += 1;
        self.state = State::Running;
        Ok(self.attempts)
    }

    fn running(&mut self, now: Duration) -> Result<(), Error> {
        self.check(now)?;
        if self.state != State::Running {
            return Err(Error::NotRunning);
        }
        Ok(())
    }

    pub fn succeed(&mut self, now: Duration) -> Result<(), Error> {
        self.running(now)?;
        self.state = State::Succeeded;
        Ok(())
    }

    pub fn fail(&mut self, now: Duration, failure: Failure) -> Result<Duration, Error> {
        self.running(now)?;
        if failure.disposition() == Disposition::Terminal {
            return Err(self.stop(Stop::Terminal(failure)));
        }
        if self.attempts >= self.policy.max_attempts {
            return Err(self.stop(Stop::Attempts));
        }
        let floor = match failure {
            Failure::Http {
                retry_after: RetryAfter::Overflow,
                ..
            } => return Err(self.stop(Stop::TimeOverflow)),
            Failure::Http {
                retry_after: RetryAfter::Delay(delay),
                ..
            } => delay,
            _ => Duration::ZERO,
        };
        let local = if self.policy.jitter {
            jittered(self.backoff, self.seed, self.attempts)
        } else {
            self.backoff
        };
        let delay = local.max(floor);
        self.budget(now, delay)?;
        let due = now
            .checked_add(delay)
            .ok_or_else(|| self.stop(Stop::TimeOverflow))?;
        self.backoff = self.backoff.saturating_mul(2).min(self.policy.max_delay);
        self.state = State::WaitingUntil(due);
        Ok(delay)
    }
}
