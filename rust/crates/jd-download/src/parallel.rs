use crate::{
    checkpoint::JobId,
    scheduler::{self, HostKey, Lease, Scheduler},
};
use jd_form::cancel::CancelToken;
use std::{
    collections::HashMap,
    fmt,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Condvar, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

pub struct Task<T> {
    pub job: JobId,
    pub host: HostKey,
    pub value: T,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Schedule(scheduler::Error),
    Spawn,
    WorkerPanicked,
    MissingTask,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Schedule(error) => error.fmt(f),
            Self::Spawn => f.write_str("could not start download worker"),
            Self::WorkerPanicked => f.write_str("download worker panicked"),
            Self::MissingTask => f.write_str("inconsistent download batch"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Schedule(error) => Some(error),
            _ => None,
        }
    }
}

struct Batch<'f, T, R> {
    scheduler: Scheduler,
    extra: usize,
    cap: &'f (dyn Fn(&T) -> Option<usize> + Sync),
    forced: &'f (dyn Fn(JobId) -> bool + Sync),
    pending: HashMap<JobId, (usize, T)>,
    active: HashMap<JobId, CancelToken>,
    results: Vec<(usize, JobId, R)>,
    failure: Option<Error>,
    admitted: usize,
}

impl<T, R> Batch<'_, T, R> {
    fn stop(&mut self, error: Error) {
        self.failure.get_or_insert(error);
        for token in self.active.values() {
            token.cancel();
        }
    }

    fn next(&mut self) -> Option<(Lease, usize, T)> {
        if self.failure.is_some() {
            return None;
        }
        let lease = self.scheduler.dispatch_forced(self.extra, self.forced)?;
        let Some((index, value)) = self.pending.remove(&lease.job()) else {
            self.stop(Error::MissingTask);
            return None;
        };
        self.active.insert(lease.job(), lease.token());
        Some((lease, index, value))
    }
}

pub fn run<T: Send, R: Send>(
    tasks: Vec<Task<T>>,
    global: usize,
    per_host: usize,
    execute: impl Fn(T, CancelToken) -> R + Sync,
) -> Result<Vec<(JobId, R)>, Error> {
    run_prioritized(tasks, global, per_host, |_| 0, execute)
}

pub fn run_prioritized<T: Send, R: Send>(
    tasks: Vec<Task<T>>,
    global: usize,
    per_host: usize,
    priority: impl Fn(JobId) -> i32,
    execute: impl Fn(T, CancelToken) -> R + Sync,
) -> Result<Vec<(JobId, R)>, Error> {
    let feed = Feed {
        global,
        per_host,
        tick: Duration::ZERO,
        linger: Duration::ZERO,
    };
    run_feed(tasks, &feed, priority, |_| Vec::new(), execute)
}

pub struct Feed {
    pub global: usize,
    pub per_host: usize,
    pub tick: Duration,
    pub linger: Duration,
}

fn admit<T, R>(
    state: &mut Batch<'_, T, R>,
    tasks: Vec<Task<T>>,
    priority: &impl Fn(JobId) -> i32,
    strict: bool,
) -> Result<(), Error> {
    for task in tasks {
        if !strict
            && (state.pending.contains_key(&task.job) || state.active.contains_key(&task.job))
        {
            continue;
        }
        if let Some(cap) = (state.cap)(&task.value) {
            state.scheduler.limit_host(task.host, cap);
        }
        state
            .scheduler
            .enqueue_package(task.job, task.host, 0, priority(task.job))
            .map_err(Error::Schedule)?;
        let index = state.admitted;
        state.admitted += 1;
        state.pending.insert(task.job, (index, task.value));
    }
    Ok(())
}

pub fn run_feed<T: Send, R: Send>(
    tasks: Vec<Task<T>>,
    feed: &Feed,
    priority: impl Fn(JobId) -> i32,
    refill: impl Fn(&dyn Fn(JobId) -> bool) -> Vec<Task<T>>,
    execute: impl Fn(T, CancelToken) -> R + Sync,
) -> Result<Vec<(JobId, R)>, Error> {
    let forced = Forced {
        cap: &|_| None,
        extra: 0,
        is_forced: &|_| false,
    };
    run_forced(tasks, feed, &forced, priority, refill, execute)
}

pub struct Forced<'f, T> {
    pub cap: &'f (dyn Fn(&T) -> Option<usize> + Sync),
    pub extra: usize,
    pub is_forced: &'f (dyn Fn(JobId) -> bool + Sync),
}

pub fn run_forced<T: Send, R: Send>(
    tasks: Vec<Task<T>>,
    feed: &Feed,
    forced: &Forced<'_, T>,
    priority: impl Fn(JobId) -> i32,
    refill: impl Fn(&dyn Fn(JobId) -> bool) -> Vec<Task<T>>,
    execute: impl Fn(T, CancelToken) -> R + Sync,
) -> Result<Vec<(JobId, R)>, Error> {
    let scheduler = Scheduler::new(feed.global, feed.per_host).map_err(Error::Schedule)?;
    let mut initial = Batch {
        scheduler,
        cap: forced.cap,
        extra: forced.extra,
        forced: forced.is_forced,
        pending: HashMap::with_capacity(tasks.len()),
        active: HashMap::new(),
        results: Vec::with_capacity(tasks.len()),
        failure: None,
        admitted: 0,
    };
    admit(&mut initial, tasks, &priority, true)?;
    let batch = Mutex::new(initial);
    let wake = Condvar::new();
    let lock = || batch.lock().unwrap_or_else(PoisonError::into_inner);
    thread::scope(|scope| {
        let mut workers = Vec::new();
        let mut quiet = Instant::now();
        loop {
            let mut state = lock();
            while let Some(first) = state.next() {
                let execute = &execute;
                let (lock, wake) = (&lock, &wake);
                let worker = thread::Builder::new().spawn_scoped(scope, move || {
                    work(first, lock, wake, execute);
                });
                if let Ok(handle) = worker {
                    workers.push(handle);
                } else {
                    state.stop(Error::Spawn);
                    break;
                }
            }
            if state.failure.is_some() || feed.tick.is_zero() {
                break;
            }
            let idle = state.active.is_empty();
            if !idle {
                state = wake
                    .wait_timeout(state, feed.tick)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
            }
            drop(state);
            let fresh = refill(&|job| {
                let state = lock();
                state.pending.contains_key(&job) || state.active.contains_key(&job)
            });
            let mut state = lock();
            if let Err(error) = admit(&mut state, fresh, &priority, false) {
                state.stop(error);
            }
            if !state.pending.is_empty() || !state.active.is_empty() {
                quiet = Instant::now();
            } else if idle && quiet.elapsed() >= feed.linger {
                break;
            } else if idle {
                drop(state);
                thread::sleep(feed.tick);
            }
        }
        for worker in workers {
            if worker.join().is_err() {
                lock().stop(Error::WorkerPanicked);
            }
        }
    });
    let mut state = batch.into_inner().unwrap_or_else(PoisonError::into_inner);
    if let Some(error) = state.failure {
        return Err(error);
    }
    if state.results.len() != state.admitted {
        return Err(Error::MissingTask);
    }
    state.results.sort_unstable_by_key(|entry| entry.0);
    Ok(state
        .results
        .into_iter()
        .map(|(_, job, value)| (job, value))
        .collect())
}

fn work<'a, 'f: 'a, T, R>(
    first: (Lease, usize, T),
    lock: &impl Fn() -> MutexGuard<'a, Batch<'f, T, R>>,
    wake: &Condvar,
    execute: &impl Fn(T, CancelToken) -> R,
) where
    T: 'f,
    R: 'a,
{
    let mut current = Some(first);
    while let Some((lease, index, value)) = current {
        let result = catch_unwind(AssertUnwindSafe(|| execute(value, lease.token())));
        let mut state = lock();
        let Ok(output) = result else {
            state.stop(Error::WorkerPanicked);
            wake.notify_all();
            return;
        };
        if let Err(error) = state.scheduler.complete(&lease) {
            state.stop(Error::Schedule(error));
            wake.notify_all();
            return;
        }
        state.active.remove(&lease.job());
        state.results.push((index, lease.job(), output));
        current = state.next();
        wake.notify_all();
    }
}
