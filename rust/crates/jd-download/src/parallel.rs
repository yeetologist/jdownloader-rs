use crate::{
    checkpoint::JobId,
    scheduler::{self, HostKey, Lease, Scheduler},
};
use jd_form::cancel::CancelToken;
use std::{
    collections::HashMap,
    fmt,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Mutex, PoisonError},
    thread,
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

struct Batch<T, R> {
    scheduler: Scheduler,
    pending: HashMap<JobId, (usize, T)>,
    active: HashMap<JobId, CancelToken>,
    results: Vec<(usize, JobId, R)>,
    failure: Option<Error>,
}

impl<T, R> Batch<T, R> {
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
        let lease = self.scheduler.dispatch()?;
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
    let mut scheduler = Scheduler::new(global, per_host).map_err(Error::Schedule)?;
    let count = tasks.len();
    let mut pending = HashMap::with_capacity(count);
    for (index, task) in tasks.into_iter().enumerate() {
        scheduler
            .enqueue_package(task.job, task.host, 0, priority(task.job))
            .map_err(Error::Schedule)?;
        pending.insert(task.job, (index, task.value));
    }
    let batch = Mutex::new(Batch {
        scheduler,
        pending,
        active: HashMap::new(),
        results: Vec::with_capacity(count),
        failure: None,
    });
    let lock = || batch.lock().unwrap_or_else(PoisonError::into_inner);
    thread::scope(|scope| {
        let mut workers = Vec::new();
        let mut state = lock();
        while let Some(first) = state.next() {
            let execute = &execute;
            let worker = thread::Builder::new().spawn_scoped(scope, move || {
                let mut current = Some(first);
                while let Some((lease, index, value)) = current {
                    let result = catch_unwind(AssertUnwindSafe(|| execute(value, lease.token())));
                    let mut state = lock();
                    let Ok(output) = result else {
                        state.stop(Error::WorkerPanicked);
                        return;
                    };
                    if let Err(error) = state.scheduler.complete(&lease) {
                        state.stop(Error::Schedule(error));
                        return;
                    }
                    state.active.remove(&lease.job());
                    state.results.push((index, lease.job(), output));
                    current = state.next();
                }
            });
            if let Ok(handle) = worker {
                workers.push(handle);
            } else {
                state.stop(Error::Spawn);
                break;
            }
        }
        drop(state);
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
    if state.results.len() != count {
        return Err(Error::MissingTask);
    }
    state.results.sort_unstable_by_key(|entry| entry.0);
    Ok(state
        .results
        .into_iter()
        .map(|(_, job, value)| (job, value))
        .collect())
}
