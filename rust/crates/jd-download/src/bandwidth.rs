use crate::{checkpoint::JobId, writecancel::MAX_WRITE};
use jd_form::cancel::CancelToken;
use std::collections::{HashMap, VecDeque};
use std::io::{self, ErrorKind, Read, Write};
use std::{fmt, time::Duration};

const BYTE: u128 = 1_000_000_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limit {
    rate: u64,
    burst: u64,
}

impl Limit {
    pub fn new(bytes_per_second: u64, burst_bytes: u64) -> Result<Self, Error> {
        if bytes_per_second == 0 {
            return Err(Error::ZeroRate);
        }
        if burst_bytes == 0 {
            return Err(Error::ZeroBurst);
        }
        Ok(Self {
            rate: bytes_per_second,
            burst: burst_bytes,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Wait {
    After(Duration),
    Turn(JobId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    ZeroRate,
    ZeroBurst,
    EmptyRequest,
    ClockRegression,
    Duplicate(JobId),
    Unknown(JobId),
    Cancelled(JobId),
    WouldBlock(Wait),
    Overrun { granted: usize, reported: usize },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroRate => f.write_str("bandwidth rate must be positive"),
            Self::ZeroBurst => f.write_str("burst must be positive"),
            Self::EmptyRequest => f.write_str("expected a nonempty request"),
            Self::ClockRegression => f.write_str("bandwidth time moved backwards"),
            Self::Duplicate(id) => write!(f, "duplicate bandwidth job {id:?}"),
            Self::Unknown(id) => write!(f, "unknown bandwidth job {id:?}"),
            Self::Cancelled(id) => write!(f, "bandwidth job {id:?} cancelled"),
            Self::WouldBlock(Wait::After(delay)) => write!(f, "retry after {delay:?}"),
            Self::WouldBlock(Wait::Turn(id)) => write!(f, "waiting for {id:?}"),
            Self::Overrun { granted, reported } => {
                write!(f, "reported {reported} bytes for a {granted} byte permit")
            }
        }
    }
}

impl std::error::Error for Error {}

struct Bucket {
    limit: Limit,
    credit: u128,
    at: Duration,
}

impl Bucket {
    fn full(limit: Limit, at: Duration) -> Self {
        Self {
            limit,
            credit: u128::from(limit.burst) * BYTE,
            at,
        }
    }

    fn refill(&mut self, now: Duration) {
        let elapsed = now.saturating_sub(self.at).as_nanos();
        let earned = elapsed.saturating_mul(u128::from(self.limit.rate));
        self.credit = self
            .credit
            .saturating_add(earned)
            .min(u128::from(self.limit.burst) * BYTE);
        self.at = now;
    }

    fn available(&self) -> usize {
        usize::try_from(self.credit / BYTE).unwrap_or(usize::MAX)
    }

    fn delay(&self) -> Duration {
        let deficit = BYTE.saturating_sub(self.credit);
        let ns = deficit.div_ceil(u128::from(self.limit.rate));
        Duration::from_nanos(u64::try_from(ns).unwrap_or(u64::MAX))
    }
}

struct Job {
    bucket: Bucket,
    token: CancelToken,
}

pub struct Limiter {
    global: Bucket,
    jobs: HashMap<JobId, Job>,
    waiting: VecDeque<JobId>,
}

impl Limiter {
    #[must_use]
    pub fn new(global: Limit, now: Duration) -> Self {
        Self {
            global: Bucket::full(global, now),
            jobs: HashMap::new(),
            waiting: VecDeque::new(),
        }
    }

    pub fn advance(&mut self, now: Duration) -> Result<(), Error> {
        if now < self.global.at {
            return Err(Error::ClockRegression);
        }
        self.global.refill(now);
        Ok(())
    }

    pub fn register(&mut self, id: JobId, limit: Limit, token: CancelToken) -> Result<(), Error> {
        let std::collections::hash_map::Entry::Vacant(entry) = self.jobs.entry(id) else {
            return Err(Error::Duplicate(id));
        };
        entry.insert(Job {
            bucket: Bucket::full(limit, self.global.at),
            token,
        });
        Ok(())
    }

    pub fn remove(&mut self, id: JobId) -> Result<(), Error> {
        self.withdraw(id)?;
        self.jobs.remove(&id);
        Ok(())
    }

    pub fn cancel(&mut self, id: JobId) -> Result<(), Error> {
        self.jobs.get(&id).ok_or(Error::Unknown(id))?.token.cancel();
        self.withdraw(id)
    }

    pub fn withdraw(&mut self, id: JobId) -> Result<(), Error> {
        if !self.jobs.contains_key(&id) {
            return Err(Error::Unknown(id));
        }
        self.waiting.retain(|other| *other != id);
        Ok(())
    }

    fn active(&mut self, id: JobId) -> Result<&mut Bucket, Error> {
        let job = self.jobs.get_mut(&id).ok_or(Error::Unknown(id))?;
        if job.token.is_cancelled() {
            return Err(Error::Cancelled(id));
        }
        job.bucket.refill(self.global.at);
        Ok(&mut job.bucket)
    }

    fn first_ready(&mut self) -> Option<JobId> {
        self.waiting.iter().copied().find(|id| {
            self.jobs.get_mut(id).is_some_and(|job| {
                job.bucket.refill(self.global.at);
                !job.token.is_cancelled() && job.bucket.available() > 0
            })
        })
    }

    pub fn request(&mut self, id: JobId, requested: usize) -> Result<Permit<'_>, Error> {
        let local = self.active(id)?;
        if requested == 0 {
            return Err(Error::EmptyRequest);
        }
        let delay = local.delay().max(self.global.delay());
        if !self.waiting.contains(&id) {
            self.waiting.push_back(id);
        }
        if !delay.is_zero() {
            return Err(Error::WouldBlock(Wait::After(delay)));
        }
        if let Some(other) = self.first_ready().filter(|other| *other != id) {
            return Err(Error::WouldBlock(Wait::Turn(other)));
        }
        self.withdraw(id)?;
        let local = &mut self.jobs.get_mut(&id).ok_or(Error::Unknown(id))?.bucket;
        let bytes = requested
            .min(MAX_WRITE)
            .min(local.available())
            .min(self.global.available());
        let cost = bytes as u128 * BYTE;
        local.credit -= cost;
        self.global.credit -= cost;
        Ok(Permit {
            global: &mut self.global,
            local,
            bytes,
            used: 0,
        })
    }
}

#[must_use]
pub struct Permit<'a> {
    global: &'a mut Bucket,
    local: &'a mut Bucket,
    bytes: usize,
    used: usize,
}

impl Permit<'_> {
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn commit(mut self, reported: usize) -> Result<(), Error> {
        self.used = reported.min(self.bytes);
        if reported > self.bytes {
            return Err(Error::Overrun {
                granted: self.bytes,
                reported,
            });
        }
        Ok(())
    }
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        let refund = (self.bytes - self.used) as u128 * BYTE;
        self.global.credit += refund;
        self.local.credit += refund;
    }
}

impl From<Error> for io::Error {
    fn from(error: Error) -> Self {
        let kind = match error {
            Error::WouldBlock(_) => ErrorKind::WouldBlock,
            Error::Overrun { .. } => ErrorKind::InvalidData,
            Error::Cancelled(_) => ErrorKind::Other,
            _ => ErrorKind::InvalidInput,
        };
        Self::new(kind, error)
    }
}

#[must_use]
pub fn wait_hint(error: &io::Error) -> Option<Wait> {
    match error.get_ref()?.downcast_ref::<Error>()? {
        Error::WouldBlock(wait) => Some(*wait),
        _ => None,
    }
}

pub struct Limited<'a, T: ?Sized> {
    limiter: &'a mut Limiter,
    id: JobId,
    inner: &'a mut T,
}

impl Limiter {
    pub fn wrap<'a, T: ?Sized>(&'a mut self, id: JobId, inner: &'a mut T) -> Limited<'a, T> {
        Limited {
            limiter: self,
            id,
            inner,
        }
    }
}

impl<T: ?Sized> Limited<'_, T> {
    fn attempt(
        &mut self,
        requested: usize,
        operation: impl FnOnce(&mut T, usize) -> io::Result<usize>,
    ) -> io::Result<usize> {
        if requested == 0 {
            self.limiter.active(self.id)?;
            return Ok(0);
        }
        let permit = self.limiter.request(self.id, requested)?;
        let n = operation(self.inner, permit.bytes())?;
        permit.commit(n)?;
        Ok(n)
    }
}

impl<R: Read + ?Sized> Read for Limited<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.attempt(buf.len(), |reader, limit| reader.read(&mut buf[..limit]))
    }
}

impl<W: Write + ?Sized> Write for Limited<'_, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.attempt(buf.len(), |writer, limit| writer.write(&buf[..limit]))
    }

    fn flush(&mut self) -> io::Result<()> {
        self.limiter.active(self.id)?;
        self.inner.flush()
    }
}
