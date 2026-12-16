mod cache;

use crate::{
    assembly::{self, Assembly},
    contentrange::{self, Segment},
    integrity::Digest,
    ranges::{ByteRange, Segments},
    retry::{Disposition, Failure, Transport},
    validators::{self, Validator},
};
use cache::Cache;
pub use cache::cleanup;
use http::{HeaderMap, Method, header::IF_RANGE};
use jd_form::cancel::{CancelToken, Cancellable};
use std::{
    fmt,
    io::{self, Read},
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    sync::{Mutex, PoisonError, mpsc},
    thread,
};
use tempfile::NamedTempFile;

const SIZE: u64 = 1 << 20;
const MAX_WORKERS: usize = 32;
type Response = http::Response<Box<dyn Read + Send>>;

pub struct Input<'a> {
    pub dir: &'a Path,
    pub total: u64,
    pub digest: Digest,
    pub validator: Validator,
    pub token: &'a CancelToken,
    pub connections: usize,
}

#[derive(Debug)]
pub enum Error {
    Connections,
    Cancelled,
    Worker,
    Request,
    Fetch(io::ErrorKind),
    Validator(validators::ValidatorError),
    Restart,
    Range(contentrange::Error),
    Read(io::ErrorKind),
    State(io::ErrorKind),
    Assembly,
    Integrity,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connections => f.write_str("at least one connection is required"),
            Self::Cancelled => f.write_str("segment download cancelled"),
            Self::Worker => f.write_str("segment worker failed"),
            Self::Request => f.write_str("cannot prepare range request"),
            Self::Fetch(kind) => write!(f, "segment request failed: {kind}"),
            Self::Validator(error) => error.fmt(f),
            Self::Restart => f.write_str("server did not honor the conditional range"),
            Self::Range(error) => error.fmt(f),
            Self::Read(kind) => write!(f, "segment read failed: {kind}"),
            Self::State(kind) => write!(f, "segment state failed: {kind}"),
            Self::Assembly => f.write_str("cannot assemble segments"),
            Self::Integrity => f.write_str("assembled file verification failed"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::State(error.kind())
    }
}

impl Error {
    fn retryable(&self) -> bool {
        match self {
            Self::Read(kind) | Self::Fetch(kind) => {
                Failure::Transport(Transport::Io(*kind)).disposition() == Disposition::Retryable
            }
            Self::Range(contentrange::Error::DeliveryMismatch { expected, actual }) => {
                actual < expected
            }
            _ => false,
        }
    }
}

impl From<assembly::Error> for Error {
    fn from(error: assembly::Error) -> Self {
        match error {
            assembly::Error::Cancelled => Self::Cancelled,
            assembly::Error::Verify(_) => Self::Integrity,
            _ => Self::Assembly,
        }
    }
}

fn download(
    validator: &Validator,
    total: u64,
    token: &CancelToken,
    fetch: &impl Fn(&HeaderMap) -> io::Result<Response>,
    range: ByteRange,
    stop: &CancelToken,
) -> Result<(Segment, Vec<u8>), Error> {
    let ByteRange::Closed(bounds) = range else {
        return Err(Error::Request);
    };
    let mut headers = HeaderMap::new();
    range
        .apply(&Method::GET, &mut headers)
        .map_err(|_| Error::Request)?;
    headers.insert(IF_RANGE, validator.if_range().map_err(Error::Validator)?);
    let response = fetch(&headers).map_err(|e| Error::Fetch(e.kind()))?;
    let (parts, body) = response.into_parts();
    let decision = validator
        .check(parts.status, &parts.headers)
        .map_err(Error::Validator)?;
    if decision != validators::Decision::Matched {
        return Err(Error::Restart);
    }
    let request = contentrange::Request {
        start: bounds.first(),
        end_inclusive: Some(bounds.last()),
        expected_total: Some(total),
    };
    let contentrange::Decision::Append(segment) = request
        .decide(parts.status, &parts.headers)
        .map_err(Error::Range)?
    else {
        return Err(Error::Restart);
    };
    let limit = segment.length() + 1;
    let mut bytes = Vec::with_capacity(usize::try_from(limit).map_err(|_| Error::Request)?);
    let reader = Cancellable::new(body, token.clone());
    Cancellable::new(reader, stop.clone())
        .take(limit)
        .read_to_end(&mut bytes)
        .map_err(|e| Error::Read(e.kind()))?;
    segment
        .check_delivered(bytes.len() as u64)
        .map_err(Error::Range)?;
    Ok((segment, bytes))
}

pub fn run(
    input: Input<'_>,
    fetch: impl Fn(&HeaderMap) -> io::Result<Response> + Sync,
    progress: impl FnMut(u64),
) -> Result<NamedTempFile, Error> {
    execute(input, fetch, progress, false)
}

pub fn resume(
    input: Input<'_>,
    fetch: impl Fn(&HeaderMap) -> io::Result<Response> + Sync,
    progress: impl FnMut(u64),
) -> Result<NamedTempFile, Error> {
    execute(input, fetch, progress, true)
}

fn recover(
    cache: &Cache,
    range: ByteRange,
    token: &CancelToken,
    stop: &CancelToken,
    request: impl Fn() -> Result<(Segment, Vec<u8>), Error>,
) -> Result<(Segment, Vec<u8>), Error> {
    let ByteRange::Closed(bounds) = range else {
        return Err(Error::Request);
    };
    if let Some(chunk) = cache.load(bounds)? {
        return Ok(chunk);
    }
    let mut retries = 2;
    loop {
        if token.is_cancelled() || stop.is_cancelled() {
            return Err(Error::Cancelled);
        }
        match request() {
            Err(e) if retries > 0 && e.retryable() => retries -= 1,
            Err(e) => return Err(e),
            Ok((segment, bytes)) => {
                cache.store(segment, &bytes)?;
                return Ok((segment, bytes));
            }
        }
    }
}

fn execute(
    input: Input<'_>,
    fetch: impl Fn(&HeaderMap) -> io::Result<Response> + Sync,
    mut progress: impl FnMut(u64),
    durable: bool,
) -> Result<NamedTempFile, Error> {
    if input.token.is_cancelled() {
        return Err(Error::Cancelled);
    }
    if input.connections == 0 {
        return Err(Error::Connections);
    }
    let cache = (durable && input.total != 0)
        .then(|| Cache::open(&input))
        .transpose()?;
    let workspace = cache.as_ref().map_or(input.dir, Cache::workspace);
    let mut assembly = Assembly::new(workspace, input.total, SIZE, input.digest)?;
    let plan = Segments::new(0, Some(input.total), SIZE).map_err(|_| Error::Request)?;
    let workers = input.connections.min(MAX_WORKERS).min(plan.size_hint().0);
    let pending = Mutex::new(plan);
    let stop = CancelToken::default();
    let validator = input.validator;
    let worker = |tx: mpsc::SyncSender<_>| {
        while !stop.is_cancelled() && !input.token.is_cancelled() {
            let Some(range) = pending
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .next()
            else {
                break;
            };
            let result = catch_unwind(AssertUnwindSafe(|| {
                let request =
                    || download(&validator, input.total, input.token, &fetch, range, &stop);
                match &cache {
                    Some(cache) => recover(cache, range, input.token, &stop, request),
                    None => request(),
                }
            }))
            .unwrap_or(Err(Error::Worker));
            if stop.is_cancelled() {
                break;
            }
            if result.is_err() {
                stop.cancel();
            }
            if tx.send(result).is_err() {
                break;
            }
        }
    };
    thread::scope(|scope| {
        let (tx, rx) = mpsc::sync_channel(0);
        let worker = &worker;
        for _ in 0..workers {
            let sender = tx.clone();
            thread::Builder::new()
                .spawn_scoped(scope, move || worker(sender))
                .map_err(|_| {
                    stop.cancel();
                    Error::Worker
                })?;
        }
        drop(tx);
        for result in rx {
            if input.token.is_cancelled() {
                return Err(Error::Cancelled);
            }
            let (segment, bytes) = result?;
            assembly
                .write(segment, &mut bytes.as_slice(), input.token)
                .inspect_err(|_| stop.cancel())?;
            progress(assembly.written());
        }
        Ok::<_, Error>(())
    })?;
    match assembly.seal(input.token) {
        Err(assembly::Error::Verify(crate::integrity::Error::Mismatch { .. }))
            if cache.is_some() =>
        {
            cleanup(input.dir)?;
            Err(Error::Integrity)
        }
        result => result.map_err(Error::from),
    }
}
