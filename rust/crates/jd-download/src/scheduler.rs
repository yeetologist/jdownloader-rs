use crate::checkpoint::JobId;
use jd_form::cancel::CancelToken;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct HostKey(pub u64);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    ZeroGlobalLimit,
    ZeroHostLimit,
    DuplicateJob,
    UnknownJob,
    StaleLease,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ZeroGlobalLimit => "global concurrency must be positive",
            Self::ZeroHostLimit => "host concurrency must be positive",
            Self::DuplicateJob => "job is already queued or running",
            Self::UnknownJob => "job is neither queued nor running",
            Self::StaleLease => "lease does not match the active run",
        })
    }
}

impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Cancellation {
    Removed,
    Requested,
}

struct Run {
    job: JobId,
    host: HostKey,
    token: CancelToken,
}

#[must_use = "only Scheduler::complete releases the running slot"]
#[derive(Clone)]
pub struct Lease(Arc<Run>);

impl Lease {
    #[must_use]
    pub fn job(&self) -> JobId {
        self.0.job
    }

    #[must_use]
    pub fn host(&self) -> HostKey {
        self.0.host
    }

    #[must_use]
    pub fn token(&self) -> CancelToken {
        self.0.token.clone()
    }
}

struct Waiting {
    job: JobId,
    priority: u8,
    package: i32,
}

struct HostQueue {
    host: HostKey,
    jobs: Vec<Waiting>,
}

pub struct Scheduler {
    global_limit: usize,
    host_limit: usize,
    queues: VecDeque<HostQueue>,
    queued: HashSet<JobId>,
    running: HashMap<JobId, Lease>,
    caps: HashMap<HostKey, usize>,
    counts: HashMap<HostKey, usize>,
    forced: HashSet<JobId>,
}

impl Scheduler {
    pub fn new(global_limit: usize, host_limit: usize) -> Result<Self, Error> {
        if global_limit == 0 {
            return Err(Error::ZeroGlobalLimit);
        }
        if host_limit == 0 {
            return Err(Error::ZeroHostLimit);
        }
        Ok(Self {
            global_limit,
            host_limit,
            queues: VecDeque::new(),
            queued: HashSet::new(),
            running: HashMap::new(),
            caps: HashMap::new(),
            counts: HashMap::new(),
            forced: HashSet::new(),
        })
    }

    #[must_use]
    pub fn queued(&self) -> usize {
        self.queued.len()
    }

    #[must_use]
    pub fn running(&self) -> usize {
        self.running.len()
    }

    #[must_use]
    pub fn running_on(&self, host: HostKey) -> usize {
        self.counts.get(&host).copied().unwrap_or_default()
    }

    pub fn enqueue(&mut self, job: JobId, host: HostKey, priority: u8) -> Result<(), Error> {
        self.enqueue_package(job, host, priority, 0)
    }

    pub(crate) fn enqueue_package(
        &mut self,
        job: JobId,
        host: HostKey,
        priority: u8,
        package: i32,
    ) -> Result<(), Error> {
        if self.running.contains_key(&job) || !self.queued.insert(job) {
            return Err(Error::DuplicateJob);
        }
        let waiting = Waiting {
            job,
            priority,
            package,
        };
        if let Some(queue) = self.queues.iter_mut().find(|queue| queue.host == host) {
            queue.jobs.push(waiting);
        } else {
            self.queues.push_back(HostQueue {
                host,
                jobs: vec![waiting],
            });
        }
        Ok(())
    }

    pub fn advance(&mut self, ticks: u64) {
        let boost = u8::try_from(ticks).unwrap_or(u8::MAX);
        for queue in &mut self.queues {
            for waiting in &mut queue.jobs {
                waiting.priority = waiting.priority.saturating_add(boost);
            }
        }
    }

    #[must_use]
    pub fn dispatch(&mut self) -> Option<Lease> {
        self.dispatch_forced(0, &|_| false)
    }

    #[must_use]
    pub fn running_forced(&self) -> usize {
        self.forced.len()
    }

    pub(crate) fn limit_host(&mut self, host: HostKey, cap: usize) {
        let bound = cap.clamp(1, self.host_limit);
        self.caps
            .entry(host)
            .and_modify(|current| *current = (*current).min(bound))
            .or_insert(bound);
    }

    fn pick(&self, only: Option<&dyn Fn(JobId) -> bool>) -> Option<(usize, usize)> {
        self.queues
            .iter()
            .enumerate()
            .filter(|(_, queue)| {
                self.running_on(queue.host)
                    < self
                        .caps
                        .get(&queue.host)
                        .copied()
                        .unwrap_or(self.host_limit)
            })
            .flat_map(|(turn, queue)| {
                queue.jobs.iter().enumerate().map(move |(index, waiting)| {
                    (
                        turn,
                        index,
                        waiting.job,
                        (waiting.package, waiting.priority),
                    )
                })
            })
            .filter(|&(_, _, job, _)| only.is_none_or(|forced| forced(job)))
            .min_by_key(|&(_, _, _, priority)| Reverse(priority))
            .map(|(turn, index, _, _)| (turn, index))
    }

    #[must_use]
    pub fn dispatch_forced(
        &mut self,
        extra: usize,
        forced: &dyn Fn(JobId) -> bool,
    ) -> Option<Lease> {
        let running = self.running();
        let normal = running < self.global_limit;
        let lane = extra > 0
            && running < self.global_limit.saturating_add(extra)
            && (self.forced.len() < extra || normal);
        let chosen = lane
            .then(|| self.pick(Some(forced)))
            .flatten()
            .map(|slot| (slot, true))
            .or_else(|| {
                normal
                    .then(|| self.pick(None))
                    .flatten()
                    .map(|slot| (slot, false))
            });
        let ((turn, index), lane) = chosen?;
        let mut queue = self.queues.remove(turn)?;
        let host = queue.host;
        let job = queue.jobs.remove(index).job;
        if !queue.jobs.is_empty() {
            self.queues.push_back(queue);
        }
        self.queued.remove(&job);
        let lease = Lease(Arc::new(Run {
            job,
            host,
            token: CancelToken::default(),
        }));
        self.running.insert(job, lease.clone());
        if lane || (extra > 0 && forced(job)) {
            self.forced.insert(job);
        }
        *self.counts.entry(host).or_default() += 1;
        self.advance(1);
        Some(lease)
    }

    pub fn cancel(&mut self, job: JobId) -> Result<Cancellation, Error> {
        if let Some(lease) = self.running.get(&job) {
            lease.0.token.cancel();
            return Ok(Cancellation::Requested);
        }
        if !self.queued.remove(&job) {
            return Err(Error::UnknownJob);
        }
        self.queues.retain_mut(|queue| {
            queue.jobs.retain(|waiting| waiting.job != job);
            !queue.jobs.is_empty()
        });
        Ok(Cancellation::Removed)
    }

    pub fn complete(&mut self, lease: &Lease) -> Result<(), Error> {
        let active = self.running.get(&lease.job()).ok_or(Error::StaleLease)?;
        if !Arc::ptr_eq(&active.0, &lease.0) {
            return Err(Error::StaleLease);
        }
        self.running.remove(&lease.job());
        self.forced.remove(&lease.job());
        if let Some(count) = self.counts.get_mut(&lease.host()) {
            *count -= 1;
            if *count == 0 {
                self.counts.remove(&lease.host());
            }
        }
        Ok(())
    }
}
