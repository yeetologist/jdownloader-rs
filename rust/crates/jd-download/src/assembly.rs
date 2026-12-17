use crate::{
    contentrange::{self, Segment},
    integrity::{self, Digest},
    ranges::{ByteRange, PlanError, Segments},
    space, writecancel,
};
use jd_form::cancel::{CancelToken, Cancellable};
use std::{
    fmt,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};
use tempfile::NamedTempFile;

pub const MAX_SEGMENTS: u64 = 1 << 20;

#[derive(Debug)]
pub enum Error {
    Plan(PlanError),
    TooManySegments(u64),
    Create(io::Error),
    Unplanned(Segment),
    Duplicate(Segment),
    Seek(io::Error),
    Copy(writecancel::CopyError),
    Range(contentrange::Error),
    Incomplete { first_missing: ByteRange },
    Cancelled,
    Sync(io::Error),
    Reopen(io::Error),
    Verify(integrity::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Plan(e) => e.fmt(f),
            Self::TooManySegments(n) => {
                write!(f, "{n} segments exceed the limit of {MAX_SEGMENTS}")
            }
            Self::Create(e) => write!(f, "cannot create assembly file: {e}"),
            Self::Unplanned(s) => write!(f, "segment outside assembly plan: {s:?}"),
            Self::Duplicate(s) => write!(f, "segment already written: {s:?}"),
            Self::Seek(e) => write!(f, "cannot position assembly file: {e}"),
            Self::Copy(e) => e.fmt(f),
            Self::Range(e) => e.fmt(f),
            Self::Incomplete { first_missing } => write!(f, "missing segment {first_missing}"),
            Self::Cancelled => f.write_str("assembly cancelled"),
            Self::Sync(e) => write!(f, "cannot sync assembly file: {e}"),
            Self::Reopen(e) => write!(f, "cannot reopen assembly file: {e}"),
            Self::Verify(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Plan(e) => Some(e),
            Self::Create(e) | Self::Seek(e) | Self::Sync(e) | Self::Reopen(e) => Some(e),
            Self::Copy(e) => Some(e),
            Self::Range(e) => Some(e),
            Self::Verify(e) => Some(e),
            Self::TooManySegments(_)
            | Self::Unplanned(_)
            | Self::Duplicate(_)
            | Self::Incomplete { .. }
            | Self::Cancelled => None,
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

#[must_use]
pub struct Assembly {
    file: NamedTempFile,
    total: u64,
    segment_size: u64,
    digest: Digest,
    plan: Segments,
    complete: Vec<bool>,
    written: u64,
}

impl Assembly {
    pub fn new(dir: &Path, total: u64, segment_size: u64, digest: Digest) -> Result<Self, Error> {
        let plan = Segments::new(0, Some(total), segment_size).map_err(Error::Plan)?;
        if total > u64::MAX / 8 {
            return Err(Error::Verify(integrity::Error::TooLong(total)));
        }
        let count = total.div_ceil(segment_size);
        if count > MAX_SEGMENTS {
            return Err(Error::TooManySegments(count));
        }
        let slots = usize::try_from(count).map_err(|_| Error::TooManySegments(count))?;
        if dir.as_os_str().is_empty() {
            return Err(Error::Create(io::ErrorKind::InvalidInput.into()));
        }
        let file = NamedTempFile::new_in(dir).map_err(Error::Create)?;
        space::preallocate(file.as_file(), total).map_err(Error::Create)?;
        Ok(Self {
            file,
            total,
            segment_size,
            digest,
            plan,
            complete: vec![false; slots],
            written: 0,
        })
    }

    #[must_use]
    pub fn written(&self) -> u64 {
        self.written
    }

    pub fn missing(&self) -> impl Iterator<Item = ByteRange> + '_ {
        self.plan
            .clone()
            .zip(&self.complete)
            .filter_map(|(range, done)| (!done).then_some(range))
    }

    fn slot(&self, segment: Segment) -> Result<usize, Error> {
        let invalid = Error::Unplanned(segment);
        if segment.total() != Some(self.total) {
            return Err(invalid);
        }
        let index = usize::try_from(segment.offset() / self.segment_size)
            .map_err(|_| Error::Unplanned(segment))?;
        let Some(ByteRange::Closed(range)) = self.plan.clone().nth(index) else {
            return Err(invalid);
        };
        if (range.first(), range.last()) != (segment.offset(), segment.end_inclusive()) {
            return Err(invalid);
        }
        if self.complete[index] {
            return Err(Error::Duplicate(segment));
        }
        Ok(index)
    }

    pub fn write<R: Read + ?Sized>(
        &mut self,
        segment: Segment,
        body: &mut R,
        token: &CancelToken,
    ) -> Result<(), Error> {
        check(token)?;
        let index = self.slot(segment)?;
        self.file
            .seek(SeekFrom::Start(segment.offset()))
            .map_err(Error::Seek)?;
        let result = writecancel::copy(body, &mut self.file, segment.length(), token.clone());
        check(token)?;
        let bytes = result.map_err(Error::Copy)?;
        segment.check_delivered(bytes).map_err(Error::Range)?;
        self.complete[index] = true;
        self.written += bytes;
        Ok(())
    }

    pub fn seal(mut self, token: &CancelToken) -> Result<NamedTempFile, Error> {
        check(token)?;
        if let Some(first_missing) = self.missing().next() {
            return Err(Error::Incomplete { first_missing });
        }
        self.file.as_file().sync_all().map_err(Error::Sync)?;
        check(token)?;
        self.file.rewind().map_err(Error::Seek)?;
        let mut reader =
            Cancellable::new(self.file.reopen().map_err(Error::Reopen)?, token.clone());
        let result = integrity::verify(&mut reader, self.total, self.digest);
        check(token)?;
        result.map_err(Error::Verify)?;
        Ok(self.file)
    }
}
