mod cache;

use crate::{
    assembly::{self, Assembly},
    contentrange::{self, ContentRange, Segment},
    integrity::Digest,
    ranges::{ByteRange, ClosedRange, Segments},
    retry::{Disposition, Failure, Transport},
    validators::{self, Validator},
};
use cache::Cache;
pub use cache::{cleanup, required_space};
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

fn whole(bounds: ClosedRange, total: u64) -> Result<Segment, Error> {
    match format!("bytes {}-{}/{total}", bounds.first(), bounds.last()).parse() {
        Ok(ContentRange::Satisfied(segment)) => Ok(segment),
        _ => Err(Error::Request),
    }
}

struct Fetch<'a, F> {
    validator: &'a Validator,
    total: u64,
    token: &'a CancelToken,
    stop: &'a CancelToken,
    request: &'a F,
}

impl<F: Fn(&HeaderMap) -> io::Result<Response>> Fetch<'_, F> {
    fn download(&self, bounds: ClosedRange, bytes: &mut Vec<u8>) -> Result<Segment, Error> {
        let full = whole(bounds, self.total)?;
        let held = bytes.len() as u64;
        if held >= full.length() {
            bytes.truncate(usize::try_from(full.length()).map_err(|_| Error::Request)?);
            return Ok(full);
        }
        let start = bounds.first() + held;
        let range = ByteRange::closed(start, bounds.last()).map_err(|_| Error::Request)?;
        let mut headers = HeaderMap::new();
        range
            .apply(&Method::GET, &mut headers)
            .map_err(|_| Error::Request)?;
        headers.insert(
            IF_RANGE,
            self.validator.if_range().map_err(Error::Validator)?,
        );
        let response = (self.request)(&headers).map_err(|e| Error::Fetch(e.kind()))?;
        let (parts, body) = response.into_parts();
        let decision = self
            .validator
            .check(parts.status, &parts.headers)
            .map_err(Error::Validator)?;
        if decision != validators::Decision::Matched {
            return Err(Error::Restart);
        }
        let request = contentrange::Request {
            start,
            end_inclusive: Some(bounds.last()),
            expected_total: Some(self.total),
        };
        let contentrange::Decision::Append(segment) = request
            .decide(parts.status, &parts.headers)
            .map_err(Error::Range)?
        else {
            return Err(Error::Restart);
        };
        bytes.reserve(usize::try_from(segment.length()).map_err(|_| Error::Request)?);
        let reader = Cancellable::new(body, self.token.clone());
        Cancellable::new(reader, self.stop.clone())
            .take(segment.length() + 1)
            .read_to_end(bytes)
            .map_err(|e| Error::Read(e.kind()))?;
        segment
            .check_delivered(bytes.len() as u64 - held)
            .map_err(Error::Range)?;
        Ok(full)
    }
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

fn recover<F: Fn(&HeaderMap) -> io::Result<Response>>(
    cache: &Cache,
    bounds: ClosedRange,
    fetch: &Fetch<'_, F>,
) -> Result<(Segment, Vec<u8>), Error> {
    if let Some(chunk) = cache.load(bounds)? {
        return Ok(chunk);
    }
    let length = bounds.last() - bounds.first() + 1;
    let mut bytes = cache.load_partial(bounds)?;
    let mut retries = 2;
    loop {
        if fetch.token.is_cancelled() || fetch.stop.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let held = bytes.len();
        match fetch.download(bounds, &mut bytes) {
            Ok(segment) => {
                cache.store(segment, &bytes)?;
                return Ok((segment, bytes));
            }
            Err(e) => {
                if bytes.len() as u64 >= length {
                    bytes.truncate(held);
                } else if bytes.len() > held {
                    cache.store_partial(bounds.first(), &bytes)?;
                }
                if retries == 0 || !e.retryable() {
                    return Err(e);
                }
                retries -= 1;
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
                let ByteRange::Closed(bounds) = range else {
                    return Err(Error::Request);
                };
                let fetch = Fetch {
                    validator: &validator,
                    total: input.total,
                    token: input.token,
                    stop: &stop,
                    request: &fetch,
                };
                if let Some(cache) = &cache {
                    return recover(cache, bounds, &fetch);
                }
                let mut bytes = Vec::new();
                fetch.download(bounds, &mut bytes).map(|s| (s, bytes))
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
