use crate::{
    checkpoint::{self, Checkpoint, JobId, Repository},
    contentrange::{self, Segment},
    integrity::{self, Digest},
    ranges::{self, ByteRange, Segments},
    rollback::{self, AppendTransaction, Recovery},
    validators::{self, Validator, ValidatorError},
    writecancel,
};
use http::{Method, Request, Response, StatusCode};
use jd_form::cancel::{CancelToken, Cancellable};
use std::{
    fmt,
    fs::File,
    io::{self, Read, Seek},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tail {
    Reject,
    Discard,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub job: JobId,
    pub validator: Validator,
    pub digest: Digest,
    pub segment_size: u64,
}

#[derive(Debug)]
pub struct Verified {
    pub file: File,
    pub checkpoint: Checkpoint,
}

#[derive(Debug)]
pub struct Failure {
    pub file: File,
    pub error: Error,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.error.fmt(f)
    }
}

impl std::error::Error for Failure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.error)
    }
}

#[derive(Debug)]
pub enum Error {
    Cancelled,
    Checkpoint(checkpoint::Error),
    Advance {
        synced: u64,
        source: checkpoint::Error,
    },
    Ahead {
        excess: u64,
    },
    Behind {
        missing: u64,
    },
    File(io::Error),
    Transaction(rollback::Error),
    Abort {
        cause: Box<Self>,
        source: rollback::Error,
    },
    Plan(ranges::PlanError),
    Apply(ranges::ApplyError),
    Validator(ValidatorError),
    Fetch(io::Error),
    Restart(StatusCode),
    Range(contentrange::Error),
    Copy(writecancel::CopyError),
    Verify(integrity::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("resume cancelled"),
            Self::Checkpoint(e) => e.fmt(f),
            Self::Advance { synced, source } => write!(
                f,
                "checkpoint update failed after syncing {synced} bytes: {source}"
            ),
            Self::Ahead { excess } => write!(f, "file has {excess} unrecorded bytes"),
            Self::Behind { missing } => write!(f, "file lacks {missing} recorded bytes"),
            Self::File(e) => write!(f, "partial file access failed: {e}"),
            Self::Transaction(e) => e.fmt(f),
            Self::Abort { cause, source } => write!(f, "{cause}; rollback failed: {source}"),
            Self::Plan(e) => e.fmt(f),
            Self::Apply(e) => e.fmt(f),
            Self::Validator(e) => e.fmt(f),
            Self::Fetch(e) => write!(f, "range fetch failed: {e}"),
            Self::Restart(status) => write!(f, "response requires restart: {status}"),
            Self::Range(e) => e.fmt(f),
            Self::Copy(e) => e.fmt(f),
            Self::Verify(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Checkpoint(e) | Self::Advance { source: e, .. } => Some(e),
            Self::File(e) | Self::Fetch(e) => Some(e),
            Self::Transaction(e) | Self::Abort { source: e, .. } => Some(e),
            Self::Plan(e) => Some(e),
            Self::Apply(e) => Some(e),
            Self::Validator(e) => Some(e),
            Self::Range(e) => Some(e),
            Self::Copy(e) => Some(e),
            Self::Verify(e) => Some(e),
            _ => None,
        }
    }
}

fn check(token: &CancelToken) -> Result<(), Error> {
    if token.is_cancelled() {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

fn reconcile(file: &File, prefix: u64, tail: Tail) -> Result<AppendTransaction, Error> {
    let recovery = Recovery::inspect(file.try_clone().map_err(Error::File)?, prefix)
        .map_err(Error::Transaction)?;
    match recovery.decision() {
        rollback::Decision::Resume => recovery.resume(),
        rollback::Decision::Ahead { .. } if tail == Tail::Discard => recovery.discard_tail(prefix),
        rollback::Decision::Ahead { excess } => return Err(Error::Ahead { excess }),
        rollback::Decision::Behind { missing } => return Err(Error::Behind { missing }),
    }
    .map_err(Error::Transaction)
}

impl Plan {
    pub async fn run<R: Read>(
        &self,
        repo: &Repository,
        mut file: File,
        tail: Tail,
        token: &CancelToken,
        mut fetch: impl FnMut(&Request<()>) -> io::Result<Response<R>>,
    ) -> Result<Verified, Failure> {
        match self
            .transfer(repo, &mut file, tail, token, &mut fetch)
            .await
        {
            Ok(checkpoint) => Ok(Verified { file, checkpoint }),
            Err(error) => Err(Failure { file, error }),
        }
    }

    async fn transfer<R: Read>(
        &self,
        repo: &Repository,
        file: &mut File,
        tail: Tail,
        token: &CancelToken,
        fetch: &mut impl FnMut(&Request<()>) -> io::Result<Response<R>>,
    ) -> Result<Checkpoint, Error> {
        check(token)?;
        let mut cp = repo
            .read(self.job)
            .await
            .map_err(Error::Checkpoint)?
            .ok_or(Error::Checkpoint(checkpoint::Error::Missing))?;
        if cp.total.checked_mul(8).is_none() {
            return Err(Error::Verify(integrity::Error::TooLong(cp.total)));
        }
        let segments =
            Segments::new(cp.prefix, Some(cp.total), self.segment_size).map_err(Error::Plan)?;
        check(token)?;
        let mut tx = reconcile(file, cp.prefix, tail)?;
        if cp.prefix == cp.total {
            self.verify(file, cp.total, token)?;
        }
        for range in segments {
            check(token)?;
            let (segment, body) = self.fetch_segment(range, cp, token, fetch)?;
            let result = self.append(&mut tx, file, cp, segment, body, token);
            if let Err(cause) = result {
                return Err(match tx.abort() {
                    Ok(_) => cause,
                    Err(source) => Error::Abort {
                        cause: Box::new(cause),
                        source,
                    },
                });
            }
            let synced = tx.baseline();
            cp = repo
                .advance(self.job, cp.generation, synced)
                .await
                .map_err(|source| Error::Advance { synced, source })?;
        }
        check(token)?;
        file.rewind().map_err(Error::File)?;
        Ok(cp)
    }

    fn fetch_segment<R: Read>(
        &self,
        range: ByteRange,
        cp: Checkpoint,
        token: &CancelToken,
        fetch: &mut impl FnMut(&Request<()>) -> io::Result<Response<R>>,
    ) -> Result<(Segment, R), Error> {
        let mut request = Request::new(());
        range
            .apply(&Method::GET, request.headers_mut())
            .map_err(Error::Apply)?;
        self.validator
            .attach(&mut request)
            .map_err(Error::Validator)?;
        let response = fetch(&request);
        check(token)?;
        let (head, body) = response.map_err(Error::Fetch)?.into_parts();
        if let validators::Decision::Restart(status) = self
            .validator
            .check(head.status, &head.headers)
            .map_err(Error::Validator)?
        {
            return Err(Error::Restart(status));
        }
        let request = contentrange::Request {
            start: cp.prefix,
            end_inclusive: match range {
                ByteRange::Closed(bounds) => Some(bounds.last()),
                _ => None,
            },
            expected_total: Some(cp.total),
        };
        match request
            .decide(head.status, &head.headers)
            .map_err(Error::Range)?
        {
            contentrange::Decision::Append(segment) => Ok((segment, body)),
            _ => Err(Error::Restart(head.status)),
        }
    }

    fn append(
        &self,
        tx: &mut AppendTransaction,
        file: &mut File,
        cp: Checkpoint,
        segment: Segment,
        mut body: impl Read,
        token: &CancelToken,
    ) -> Result<(), Error> {
        let copied = writecancel::copy(&mut body, tx, segment.length(), token.clone());
        check(token)?;
        let end = segment
            .check_delivered(copied.map_err(Error::Copy)?)
            .map_err(Error::Range)?;
        if end == cp.total {
            self.verify(file, cp.total, token)?;
        }
        tx.checkpoint(cp.prefix, end).map_err(Error::Transaction)
    }

    fn verify(&self, file: &mut File, total: u64, token: &CancelToken) -> Result<(), Error> {
        file.rewind().map_err(Error::File)?;
        let mut reader = Cancellable::new(file, token.clone());
        let result = integrity::verify(&mut reader, total, self.digest);
        check(token)?;
        result.map_err(Error::Verify)
    }
}
