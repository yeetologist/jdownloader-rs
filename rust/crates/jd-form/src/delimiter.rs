use std::fmt;
use std::sync::OnceLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub const PREFIX: &str = "---------------------";
pub const RANDOM_MIN: u64 = 100_000_000_000_000;
pub const RANDOM_MAX: u64 = 999_999_999_999_999;
pub const MAX_LENGTH: usize = 70;

#[derive(Debug)]
pub enum Error {
    Random(getrandom::Error),
    Clock,
    RandomRange(u64),
    TooLong(usize),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Random(error) => write!(f, "random source failed: {error}"),
            Self::Clock => f.write_str("system clock is before the Unix epoch"),
            Self::RandomRange(value) => write!(f, "random component {value} is out of range"),
            Self::TooLong(length) => write!(
                f,
                "delimiter has {length} characters after the leading hyphens"
            ),
        }
    }
}

impl std::error::Error for Error {}

pub fn compose(millis: u64, random: u64, ticks: u64) -> Result<String, Error> {
    if !(RANDOM_MIN..RANDOM_MAX).contains(&random) {
        return Err(Error::RandomRange(random));
    }
    let delimiter = format!("{PREFIX}{millis}{random}{ticks}");
    let length = delimiter.len() - 2;
    if length > MAX_LENGTH {
        return Err(Error::TooLong(length));
    }
    Ok(delimiter)
}

fn random() -> Result<u64, Error> {
    let span = RANDOM_MAX - RANDOM_MIN;
    let limit = u64::MAX - u64::MAX % span;
    loop {
        let value = getrandom::u64().map_err(Error::Random)?;
        if value < limit {
            return Ok(RANDOM_MIN + value % span);
        }
    }
}

fn ticks() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    let elapsed = START.get_or_init(Instant::now).elapsed().as_nanos();
    u64::try_from(elapsed).unwrap_or(u64::MAX)
}

pub fn generate() -> Result<String, Error> {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error::Clock)?
        .as_millis();
    let millis = u64::try_from(millis).map_err(|_| Error::Clock)?;
    compose(millis, random()?, ticks())
}
