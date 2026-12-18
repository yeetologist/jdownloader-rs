use crate::{
    integrity::{self, Digest},
    queue::{self, Claim, JobId, Queue},
    retry::{self, Failure, Policy, Retry, Stop, Transport},
};
use jd_form::cancel::{CancelToken, Cancellable};
use std::{
    collections::HashMap,
    fmt, fs, io,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::time::{Instant, sleep};

pub struct Binding<R> {
    pub total: u64,
    pub resource: R,
    pub publication: Option<Publication>,
}

pub struct Publication {
    pub trusted_path: PathBuf,
    pub digest: Digest,
}

#[derive(Debug)]
pub enum Outcome<T> {
    Executed(T),
    Reconciled,
}

#[derive(Debug)]
pub enum Error {
    NoAttempts,
    Cancelled,
    Queue(queue::Error),
    Unbound(JobId),
    WrongTotal(JobId),
    Inspect(JobId, io::Error),
    Verify(JobId, integrity::Error),
    Retry(JobId, retry::Error),
    Execute(JobId, retry::Error, io::Error),
    Requeue(JobId, queue::Error, Box<Self>),
    Complete(JobId, queue::Error),
    MissingResult,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAttempts => f.write_str("at least one attempt is required"),
            Self::Cancelled => f.write_str("queue execution cancelled"),
            Self::Queue(e) => e.fmt(f),
            Self::Unbound(id) => write!(f, "no resource bound to job {}", id.0),
            Self::WrongTotal(id) => write!(f, "resource length differs for job {}", id.0),
            Self::Inspect(id, e) => write!(f, "cannot inspect job {} output: {e}", id.0),
            Self::Verify(id, e) => write!(f, "cannot verify job {} output: {e}", id.0),
            Self::Retry(id, e) => write!(f, "job {}: {e}", id.0),
            Self::Execute(id, reason, e) => write!(f, "job {}: {reason}: {e}", id.0),
            Self::Requeue(id, e, cause) => write!(f, "cannot requeue job {}: {e}; {cause}", id.0),
            Self::Complete(id, e) => write!(
                f,
                "job {} succeeded but recording completion failed: {e}",
                id.0
            ),
            Self::MissingResult => f.write_str("new queue did not execute its job"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Queue(e) | Self::Requeue(_, e, _) | Self::Complete(_, e) => Some(e),
            Self::Inspect(_, e) | Self::Execute(_, _, e) => Some(e),
            Self::Verify(_, e) => Some(e),
            Self::Retry(_, e) => Some(e),
            _ => None,
        }
    }
}

impl From<queue::Error> for Error {
    fn from(error: queue::Error) -> Self {
        Self::Queue(error)
    }
}

impl Publication {
    fn verified(&self, job: JobId, total: u64, token: &CancelToken) -> Result<bool, Error> {
        let path = &self.trusted_path;
        match path.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(Error::Inspect(job, e)),
            Ok(meta) if !meta.is_file() => {
                return Err(Error::Inspect(
                    job,
                    io::Error::other("expected regular output file"),
                ));
            }
            Ok(_) => (),
        }
        let file = fs::File::open(path).map_err(|e| Error::Inspect(job, e))?;
        let mut reader = Cancellable::new(file, token.clone());
        let result = integrity::verify(&mut reader, total, self.digest);
        if token.is_cancelled() {
            return Err(Error::Cancelled);
        }
        result.map_err(|e| Error::Verify(job, e))?;
        Ok(true)
    }
}

fn stopped(job: JobId, reason: retry::Error, last: Option<io::Error>) -> Error {
    match (reason, last) {
        (retry::Error::Stopped(Stop::Cancelled), _) => Error::Cancelled,
        (_, Some(e)) => Error::Execute(job, reason, e),
        (_, None) => Error::Retry(job, reason),
    }
}

async fn dispatch<R, T>(
    claim: Claim,
    bindings: &mut HashMap<JobId, Binding<R>, impl std::hash::BuildHasher>,
    token: &CancelToken,
    policy: Policy,
    execute: &mut impl AsyncFnMut(&mut R) -> io::Result<T>,
) -> Result<Outcome<T>, Error> {
    let entry = claim.entry();
    let job = entry.job;
    let binding = bindings.get_mut(&job).ok_or(Error::Unbound(job))?;
    if binding.total != entry.total {
        return Err(Error::WrongTotal(job));
    }
    let start = Instant::now();
    let mut retry = Retry::with_policy(policy, job.0, token.clone(), Duration::ZERO, None);
    let mut last = None;
    loop {
        retry
            .begin(start.elapsed())
            .map_err(|e| stopped(job, e, last.take()))?;
        if let Some(output) = &binding.publication
            && output.verified(job, entry.total, token)?
        {
            return Ok(Outcome::Reconciled);
        }
        match execute(&mut binding.resource).await {
            Ok(result) => return Ok(Outcome::Executed(result)),
            Err(error) => {
                let failure = Failure::Transport(Transport::Io(error.kind()));
                last = Some(error);
                let now = start.elapsed();
                let delay = retry
                    .fail(now, failure)
                    .map_err(|e| stopped(job, e, last.take()))?;
                let due = now + delay;
                while start.elapsed() < due {
                    let left = due.saturating_sub(start.elapsed());
                    if token.is_cancelled() {
                        return Err(Error::Cancelled);
                    }
                    sleep(left.min(Duration::from_millis(25))).await;
                }
            }
        }
    }
}

pub async fn run_batch<R, T>(
    queue: &Queue,
    bindings: &mut HashMap<JobId, Binding<R>, impl std::hash::BuildHasher>,
    token: &CancelToken,
    policy: Policy,
    limit: usize,
    mut execute: impl AsyncFnMut(&mut R) -> io::Result<T>,
    mut completed: impl FnMut(JobId, Outcome<T>),
) -> Result<usize, Error> {
    if policy.max_attempts == 0 {
        return Err(Error::NoAttempts);
    }
    let mut count = 0;
    while count < limit {
        if token.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let Some(claim) = queue.claim().await? else {
            break;
        };
        let job = claim.entry().job;
        match dispatch(claim, bindings, token, policy, &mut execute).await {
            Ok(result) => {
                queue
                    .complete(claim)
                    .await
                    .map_err(|e| Error::Complete(job, e))?;
                completed(job, result);
                count += 1;
            }
            Err(cause) => {
                if let Err(e) = queue.requeue(claim).await {
                    return Err(Error::Requeue(job, e, Box::new(cause)));
                }
                return Err(cause);
            }
        }
    }
    Ok(count)
}

pub async fn run_one<T, F>(
    db: &Path,
    total: u64,
    token: &CancelToken,
    attempts: u32,
    execute: F,
) -> Result<T, Error>
where
    F: FnMut() -> io::Result<T>,
{
    if attempts == 0 {
        return Err(Error::NoAttempts);
    }
    let queue = Queue::create(db).await?;
    let job = JobId(1);
    queue.enqueue(job, 0, total).await?;
    let binding = Binding {
        total,
        resource: execute,
        publication: None,
    };
    let mut result = None;
    run_batch(
        &queue,
        &mut HashMap::from([(job, binding)]),
        token,
        Policy {
            max_attempts: attempts,
            ..Policy::default()
        },
        1,
        async |action| action(),
        |_, outcome| {
            if let Outcome::Executed(value) = outcome {
                result = Some(value);
            }
        },
    )
    .await?;
    result.ok_or(Error::MissingResult)
}
