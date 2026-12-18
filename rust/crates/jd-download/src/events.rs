use crate::{checkpoint::JobId, progress};
use jd_form::cancel::CancelToken;
use std::{
    collections::{HashMap, VecDeque},
    fmt,
    sync::{Arc, Condvar, Mutex, MutexGuard, Weak},
    time::Duration,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Transfer,
    Output,
    Integrity,
    Checkpoint,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Started,
    Progress,
    Paused,
    Resumed,
    Finished,
    Cancelled,
    Failed(Failure),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Event {
    pub sequence: u64,
    pub job: JobId,
    pub attempt: u64,
    pub kind: Kind,
    pub offset: u64,
    pub position: u64,
    pub total: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Cursor {
    Oldest,
    Live,
    At(u64),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidCapacity,
    Exhausted,
    Poisoned,
    AlreadyActive,
    StaleAttempt,
    Regression,
    ExceedsTotal,
    Incomplete,
    MismatchedProgress,
    Paused,
    NotPaused,
    Unsubscribed,
    FutureCursor,
    Lagged { missed: u64 },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidCapacity => "invalid replay capacity",
            Self::Exhausted => "event sequence exhausted",
            Self::Poisoned => "event bus lock poisoned",
            Self::AlreadyActive => "job is already active",
            Self::StaleAttempt => "job attempt is no longer active",
            Self::Regression => "job position would decrease",
            Self::ExceedsTotal => "job position exceeds total",
            Self::Incomplete => "job has not reached its declared total",
            Self::MismatchedProgress => "progress snapshot does not match attempt",
            Self::Paused => "job is paused",
            Self::NotPaused => "job is not paused",
            Self::Unsubscribed => "subscription cancelled",
            Self::FutureCursor => "cursor beyond latest event",
            Self::Lagged { missed } => return write!(f, "missed {missed} evicted events"),
        })
    }
}

impl std::error::Error for Error {}

type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Aggregate {
    pub position: u128,
    pub written: u128,
    pub known_total: u128,
    pub unknown_totals: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ActiveJob {
    pub job: JobId,
    pub attempt: u64,
    pub offset: u64,
    pub position: u64,
    pub total: Option<u64>,
    pub paused: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Snapshot {
    pub next_sequence: u64,
    pub jobs: Vec<ActiveJob>,
}

impl Snapshot {
    #[must_use]
    pub fn aggregate(&self) -> Aggregate {
        let mut sum = Aggregate::default();
        for job in &self.jobs {
            sum.position += u128::from(job.position);
            sum.written += u128::from(job.position.saturating_sub(job.offset));
            if let Some(total) = job.total {
                sum.known_total += u128::from(total);
            } else {
                sum.unknown_totals += 1;
            }
        }
        sum
    }
}

struct State {
    capacity: usize,
    history: VecDeque<Event>,
    next: u64,
    active: HashMap<JobId, ActiveJob>,
}

impl State {
    fn oldest(&self) -> u64 {
        self.next - self.history.len() as u64
    }

    fn publish(&mut self, job: ActiveJob, kind: Kind, changed: &Condvar) -> Result<()> {
        let sequence = self.next;
        let next = sequence.checked_add(1).ok_or(Error::Exhausted)?;
        match kind {
            Kind::Finished | Kind::Cancelled | Kind::Failed(_) => {
                self.active.remove(&job.job);
            }
            Kind::Started | Kind::Progress | Kind::Paused | Kind::Resumed => {
                let terminal_slots = self.active.len() as u64 + u64::from(kind == Kind::Started);
                if u64::MAX - next < terminal_slots {
                    return Err(Error::Exhausted);
                }
                self.active.insert(job.job, job);
            }
        }
        self.next = next;
        if self.history.len() == self.capacity {
            self.history.pop_front();
        }
        self.history.push_back(Event {
            sequence,
            kind,
            job: job.job,
            attempt: job.attempt,
            offset: job.offset,
            position: job.position,
            total: job.total,
        });
        changed.notify_all();
        Ok(())
    }
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Clone)]
pub struct EventBus(Arc<Shared>);

impl EventBus {
    pub fn new(capacity: usize) -> Result<Self> {
        if capacity == 0 || capacity > isize::MAX as usize / size_of::<Event>() {
            return Err(Error::InvalidCapacity);
        }
        Ok(Self(Arc::new(Shared {
            changed: Condvar::new(),
            state: Mutex::new(State {
                capacity,
                history: VecDeque::new(),
                next: 0,
                active: HashMap::new(),
            }),
        })))
    }

    fn lock(&self) -> Result<MutexGuard<'_, State>> {
        self.0.state.lock().map_err(|_| Error::Poisoned)
    }

    pub fn start(&self, job: JobId, offset: u64, total: Option<u64>) -> Result<Attempt> {
        if total.is_some_and(|size| offset > size) {
            return Err(Error::ExceedsTotal);
        }
        let mut state = self.lock()?;
        if state.active.contains_key(&job) {
            return Err(Error::AlreadyActive);
        }
        let attempt = state.next;
        state.publish(
            ActiveJob {
                job,
                attempt,
                offset,
                position: offset,
                total,
                paused: false,
            },
            Kind::Started,
            &self.0.changed,
        )?;
        Ok(Attempt {
            bus: self.clone(),
            job,
            id: attempt,
        })
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        let state = self.lock()?;
        let mut snapshot = Snapshot {
            next_sequence: state.next,
            jobs: state.active.values().copied().collect(),
        };
        drop(state);
        snapshot.jobs.sort_unstable_by_key(|entry| entry.job.0);
        Ok(snapshot)
    }

    pub fn subscribe(&self, cursor: Cursor) -> Result<Subscription> {
        let state = self.lock()?;
        let next = match cursor {
            Cursor::Oldest => state.oldest(),
            Cursor::Live => state.next,
            Cursor::At(sequence) if sequence <= state.next => sequence,
            Cursor::At(_) => return Err(Error::FutureCursor),
        };
        Ok(Subscription {
            bus: self.clone(),
            next,
            cancelled: CancelToken::default(),
        })
    }
}

#[must_use]
pub struct Attempt {
    bus: EventBus,
    job: JobId,
    id: u64,
}

impl Attempt {
    fn active(&self, state: &State) -> Result<ActiveJob> {
        state
            .active
            .get(&self.job)
            .copied()
            .filter(|job| job.attempt == self.id)
            .ok_or(Error::StaleAttempt)
    }

    fn transition(&self, kind: Kind) -> Result<()> {
        let mut state = self.bus.lock()?;
        let mut job = self.active(&state)?;
        match kind {
            Kind::Cancelled | Kind::Failed(_) => (),
            Kind::Resumed if !job.paused => return Err(Error::NotPaused),
            Kind::Resumed => job.paused = false,
            _ if job.paused => return Err(Error::Paused),
            Kind::Paused => job.paused = true,
            Kind::Finished if job.total.is_some_and(|size| job.position < size) => {
                return Err(Error::Incomplete);
            }
            _ => (),
        }
        state.publish(job, kind, &self.bus.0.changed)
    }

    fn advance(&self, position: u64, sample: Option<progress::Snapshot>) -> Result<()> {
        let mut state = self.bus.lock()?;
        let mut job = self.active(&state)?;
        if job.paused {
            return Err(Error::Paused);
        }
        if let Some(sample) = sample
            && (sample.offset != job.offset
                || sample.total != job.total
                || sample.offset.checked_add(sample.written) != Some(sample.position))
        {
            return Err(Error::MismatchedProgress);
        }

        if position < job.position {
            return Err(Error::Regression);
        }
        if job.total.is_some_and(|size| position > size) {
            return Err(Error::ExceedsTotal);
        }
        if position == job.position {
            return Ok(());
        }
        job.position = position;
        state.publish(job, Kind::Progress, &self.bus.0.changed)
    }

    pub fn progress(&self, position: u64) -> Result<()> {
        self.advance(position, None)
    }

    pub fn report(&self, snapshot: progress::Snapshot) -> Result<()> {
        self.advance(snapshot.position, Some(snapshot))
    }

    pub fn pause(&self) -> Result<()> {
        self.transition(Kind::Paused)
    }

    pub fn resume(&self) -> Result<()> {
        self.transition(Kind::Resumed)
    }

    pub fn finish(&self) -> Result<()> {
        self.transition(Kind::Finished)
    }

    pub fn fail(&self, reason: Failure) -> Result<()> {
        self.transition(Kind::Failed(reason))
    }

    pub fn cancel(&self) -> Result<()> {
        self.transition(Kind::Cancelled)
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        let _ = self.cancel();
    }
}

#[derive(Clone)]
pub struct Cancellation {
    shared: Weak<Shared>,
    token: CancelToken,
}

impl Cancellation {
    pub fn cancel(&self) -> Result<()> {
        if let Some(shared) = self.shared.upgrade() {
            let _guard = shared.state.lock().map_err(|_| Error::Poisoned)?;
            self.token.cancel();
            shared.changed.notify_all();
        }
        Ok(())
    }
}

pub struct Subscription {
    cancelled: CancelToken,
    bus: EventBus,
    next: u64,
}

impl Subscription {
    #[must_use]
    pub fn next_sequence(&self) -> u64 {
        self.next
    }

    #[must_use]
    pub fn cancellation(&self) -> Cancellation {
        Cancellation {
            shared: Arc::downgrade(&self.bus.0),
            token: self.cancelled.clone(),
        }
    }

    pub fn poll(&mut self) -> Result<Option<Event>> {
        self.wait(Duration::ZERO)
    }

    pub fn wait(&mut self, timeout: Duration) -> Result<Option<Event>> {
        let mut state = self.bus.lock()?;
        if !timeout.is_zero() {
            (state, _) = self
                .bus
                .0
                .changed
                .wait_timeout_while(state, timeout, |state| {
                    self.next == state.next && !self.cancelled.is_cancelled()
                })
                .map_err(|_| Error::Poisoned)?;
        }
        if self.cancelled.is_cancelled() {
            return Err(Error::Unsubscribed);
        }
        let oldest = state.oldest();
        if self.next < oldest {
            let missed = oldest - self.next;
            self.next = oldest;
            return Err(Error::Lagged { missed });
        }
        let index = usize::try_from(self.next - oldest).map_err(|_| Error::Exhausted)?;
        let event = state.history.get(index).copied();
        if event.is_some() {
            self.next += 1;
        }
        Ok(event)
    }
}

#[cfg(test)]
mod tests {
    use super::{Cursor, Error, EventBus, JobId, Kind};

    #[test]
    fn last_sequences_are_reserved_for_active_attempt_cleanup() -> Result<(), Error> {
        let bus = EventBus::new(4)?;
        bus.lock()?.next = u64::MAX - 4;
        let mut sub = bus.subscribe(Cursor::Live)?;
        let first = bus.start(JobId(1), 0, None)?;
        let second = bus.start(JobId(2), 0, None)?;
        assert_eq!(first.progress(1), Err(Error::Exhausted));
        assert!(matches!(
            bus.start(JobId(3), 0, None),
            Err(Error::Exhausted)
        ));
        assert_eq!(bus.snapshot()?.aggregate().position, 0);
        first.finish()?;
        drop(second);
        assert_eq!(bus.snapshot()?.jobs, []);
        for kind in [
            Kind::Started,
            Kind::Started,
            Kind::Finished,
            Kind::Cancelled,
        ] {
            assert_eq!(sub.poll()?.unwrap().kind, kind);
        }
        assert_eq!(sub.next_sequence(), u64::MAX);
        assert_eq!(sub.poll()?, None);
        assert!(matches!(
            bus.start(JobId(4), 0, None),
            Err(Error::Exhausted)
        ));
        Ok(())
    }
}
