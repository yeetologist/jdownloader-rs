use std::collections::VecDeque;
use std::fmt;
use std::io::{self, Write};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    Running,
    Paused,
    Finished,
    Failed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    ClockRegression,
    InvalidState(State),
    Overflow,
    ExceedsTotal,
    Incomplete,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ClockRegression => f.write_str("progress time moved backwards"),
            Self::InvalidState(state) => write!(f, "invalid operation while {state:?}"),
            Self::Overflow => f.write_str("download position exceeds u64"),
            Self::ExceedsTotal => f.write_str("download exceeds declared length"),
            Self::Incomplete => f.write_str("download shorter than declared length"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Snapshot {
    pub state: State,
    pub offset: u64,
    pub written: u64,
    pub position: u64,
    pub total: Option<u64>,
    pub remaining: Option<u64>,
    pub active: Duration,
    pub bytes_per_second: Option<u128>,
    pub eta: Option<Duration>,
}

const NANOS: u128 = 1_000_000_000;
const BUCKET_NS: u128 = NANOS / 10;
const BUCKETS: u128 = 100;

#[derive(Debug, Default)]
struct Window {
    buckets: VecDeque<(u128, u64)>,
    bytes: u64,
    elapsed_ns: u128,
}

impl Window {
    fn advance(&mut self, active: Duration) {
        let tick = active.as_nanos() / BUCKET_NS;
        let first = tick.saturating_sub(BUCKETS - 1);
        self.elapsed_ns = active.as_nanos() - first * BUCKET_NS;
        while let Some((_, expired)) = self.buckets.pop_front_if(|(time, _)| *time < first) {
            self.bytes -= expired;
        }
    }

    fn add(&mut self, active: Duration, bytes: u64) {
        let tick = active.as_nanos() / BUCKET_NS;
        if bytes > 0 {
            self.bytes += bytes;
            match self.buckets.back_mut() {
                Some((time, count)) if *time == tick => *count += bytes,
                _ => self.buckets.push_back((tick, bytes)),
            }
        }
    }

    fn rate(&self) -> Option<u128> {
        (u128::from(self.bytes) * NANOS).checked_div(self.elapsed_ns)
    }

    fn eta(&self, remaining: u64) -> Option<Duration> {
        if remaining == 0 {
            return Some(Duration::ZERO);
        }
        if self.elapsed_ns == 0 || self.bytes == 0 {
            return None;
        }
        let ns = (u128::from(remaining) * self.elapsed_ns).div_ceil(u128::from(self.bytes));
        Some(Duration::new(
            (ns / NANOS).try_into().ok()?,
            (ns % NANOS).try_into().ok()?,
        ))
    }
}

#[derive(Debug)]
pub struct Progress {
    state: State,
    offset: u64,
    position: u64,
    total: Option<u64>,
    last: Duration,
    active: Duration,
    window: Window,
}

impl Progress {
    pub fn new(offset: u64, total: Option<u64>, now: Duration) -> Result<Self, Error> {
        if total.is_some_and(|length| offset > length) {
            return Err(Error::ExceedsTotal);
        }
        Ok(Self {
            state: State::Running,
            offset,
            position: offset,
            total,
            last: now,
            active: Duration::ZERO,
            window: Window::default(),
        })
    }

    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        let remaining = self.total.map(|total| total - self.position);
        let eta = match self.state {
            State::Running => remaining.and_then(|bytes| self.window.eta(bytes)),
            State::Finished => Some(Duration::ZERO),
            State::Paused | State::Failed => None,
        };
        Snapshot {
            state: self.state,
            offset: self.offset,
            written: self.position - self.offset,
            position: self.position,
            total: self.total,
            remaining,
            active: self.active,
            bytes_per_second: self.window.rate(),
            eta,
        }
    }

    fn require(&self, state: State) -> Result<(), Error> {
        if self.state == state {
            Ok(())
        } else {
            Err(Error::InvalidState(self.state))
        }
    }

    fn advance(&mut self, now: Duration) -> Result<(), Error> {
        let elapsed = now.checked_sub(self.last).ok_or(Error::ClockRegression)?;
        match self.state {
            State::Running => {
                self.active += elapsed;
                self.window.advance(self.active);
            }
            State::Paused => {}
            state => return Err(Error::InvalidState(state)),
        }
        self.last = now;
        Ok(())
    }

    pub fn sample(&mut self, now: Duration) -> Result<Snapshot, Error> {
        self.advance(now)?;
        Ok(self.snapshot())
    }

    fn room(&self) -> u64 {
        self.total.unwrap_or(u64::MAX) - self.position
    }

    fn capacity_error(&self) -> Error {
        if self.total.is_some() {
            Error::ExceedsTotal
        } else {
            Error::Overflow
        }
    }

    fn accept(&mut self, bytes: u64) {
        self.position += bytes;
        self.window.add(self.active, bytes);
    }

    pub fn record(&mut self, bytes: u64, now: Duration) -> Result<(), Error> {
        self.require(State::Running)?;
        if bytes > self.room() {
            return Err(self.capacity_error());
        }
        self.advance(now)?;
        self.accept(bytes);
        Ok(())
    }

    pub fn pause(&mut self, now: Duration) -> Result<(), Error> {
        self.require(State::Running)?;
        self.advance(now)?;
        self.state = State::Paused;
        Ok(())
    }

    pub fn resume(&mut self, now: Duration) -> Result<(), Error> {
        self.require(State::Paused)?;
        self.advance(now)?;
        self.state = State::Running;
        Ok(())
    }

    pub fn finish(&mut self, now: Duration) -> Result<(), Error> {
        self.require(State::Running)?;
        if self.total.is_some_and(|length| self.position < length) {
            return Err(Error::Incomplete);
        }
        self.advance(now)?;
        self.state = State::Finished;
        Ok(())
    }

    pub fn fail(&mut self, now: Duration) -> Result<(), Error> {
        self.advance(now)?;
        self.state = State::Failed;
        Ok(())
    }

    pub fn writer<W: Write, C: FnMut() -> Duration>(
        &mut self,
        sink: W,
        clock: C,
    ) -> ProgressWriter<'_, W, C> {
        ProgressWriter {
            progress: self,
            sink,
            clock,
        }
    }
}

pub struct ProgressWriter<'a, W, C> {
    progress: &'a mut Progress,
    sink: W,
    clock: C,
}

impl<W, C> ProgressWriter<'_, W, C> {
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        self.progress.snapshot()
    }

    pub fn into_inner(self) -> W {
        self.sink
    }
}

impl<W: Write, C: FnMut() -> Duration> ProgressWriter<'_, W, C> {
    fn begin(&mut self) -> io::Result<()> {
        self.progress
            .require(State::Running)
            .map_err(io::Error::other)?;
        self.progress
            .advance((self.clock)())
            .map_err(io::Error::other)
    }
}

impl<W: Write, C: FnMut() -> Duration> Write for ProgressWriter<'_, W, C> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.begin()?;
        if buf.is_empty() {
            return Ok(0);
        }
        let room = self.progress.room();
        if room == 0 {
            return Err(io::Error::other(self.progress.capacity_error()));
        }
        let limit = usize::try_from(room).map_or(buf.len(), |n| n.min(buf.len()));
        let n = self.sink.write(&buf[..limit])?;
        if n > limit {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.progress.accept(n as u64);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.begin()?;
        self.sink.flush()
    }
}
