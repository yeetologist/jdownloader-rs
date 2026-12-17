use crate::retry::{self, Failure, Policy, Retry, Stop, Transport};
use http::Response;
use jd_form::cancel::CancelToken;
use std::{
    fmt,
    io::{self, ErrorKind, Read},
    thread,
    time::{Duration, Instant, SystemTime},
};

#[derive(Debug)]
pub enum Error {
    Cancelled,
    Transport(ErrorKind),
    Policy(retry::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("GET cancelled"),
            Self::Transport(kind) => write!(f, "GET failed: {kind}"),
            Self::Policy(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

fn cancelled() -> io::Error {
    io::Error::new(ErrorKind::Interrupted, Error::Cancelled)
}

fn wait(token: &CancelToken, delay: Duration) -> io::Result<()> {
    let start = Instant::now();
    loop {
        if token.is_cancelled() {
            return Err(cancelled());
        }
        let left = delay.saturating_sub(start.elapsed());
        if left.is_zero() {
            return Ok(());
        }
        thread::sleep(left.min(Duration::from_millis(25)));
    }
}

#[must_use]
pub fn policy() -> Policy {
    Policy {
        max_attempts: 3,
        max_elapsed: Duration::from_secs(5),
        ..Policy::default()
    }
}

pub fn get(
    token: &CancelToken,
    fetch: impl FnMut() -> io::Result<Response<Box<dyn Read + Send>>>,
) -> io::Result<Response<Box<dyn Read + Send>>> {
    get_with(policy(), token, fetch)
}

pub fn get_with(
    policy: Policy,
    token: &CancelToken,
    mut fetch: impl FnMut() -> io::Result<Response<Box<dyn Read + Send>>>,
) -> io::Result<Response<Box<dyn Read + Send>>> {
    let seed = u64::from(
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .subsec_nanos(),
    );
    let mut scheduled_wait = Duration::ZERO;
    let mut retry = Retry::with_policy(policy, seed, token.clone(), scheduled_wait, None);
    loop {
        retry.begin(scheduled_wait).map_err(|error| match error {
            retry::Error::Stopped(Stop::Cancelled) => cancelled(),
            other => io::Error::other(Error::Policy(other)),
        })?;
        let result =
            fetch().map_err(|error| io::Error::new(error.kind(), Error::Transport(error.kind())));
        if token.is_cancelled() {
            return Err(cancelled());
        }
        let failure = match &result {
            Ok(response) if response.status().is_success() => return result,
            Ok(response) => Failure::http(response.status(), response.headers(), SystemTime::now()),
            Err(error) => Failure::Transport(Transport::Io(error.kind())),
        };
        let delay = match retry.fail(scheduled_wait, failure) {
            Ok(delay) => delay,
            Err(retry::Error::Stopped(Stop::Cancelled)) => return Err(cancelled()),
            Err(_) => return result,
        };
        drop(result);
        wait(token, delay)?;
        scheduled_wait += delay;
    }
}
