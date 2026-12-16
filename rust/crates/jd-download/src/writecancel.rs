use jd_form::{cancel::CancelToken, transfer};
use std::fmt;
use std::io::{self, ErrorKind, Read, Write};

pub const MAX_WRITE: usize = 8192;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stage {
    Read,
    Write,
    Flush,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Cancelled(pub Stage);

impl fmt::Display for Cancelled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cancelled during {:?}", self.0)
    }
}

impl std::error::Error for Cancelled {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    Ready,
    Dirty,
    Flushed,
    Failed(ErrorKind),
    Cancelled,
}

fn check(token: &CancelToken, stage: Stage) -> io::Result<()> {
    if token.is_cancelled() {
        return Err(io::Error::other(Cancelled(stage)));
    }
    Ok(())
}

fn retry<T>(
    token: &CancelToken,
    stage: Stage,
    mut attempt: impl FnMut() -> io::Result<T>,
) -> io::Result<T> {
    loop {
        check(token, stage)?;
        match attempt() {
            Err(e) if e.kind() == ErrorKind::Interrupted => (),
            result => return result,
        }
    }
}

pub struct CancelWriter<W> {
    inner: W,
    token: CancelToken,
    written: u64,
    state: State,
}

impl<W> CancelWriter<W> {
    pub fn new(inner: W, token: CancelToken) -> Self {
        Self {
            inner,
            token,
            written: 0,
            state: State::Ready,
        }
    }

    #[must_use]
    pub fn written(&self) -> u64 {
        self.written
    }

    #[must_use]
    pub fn state(&self) -> State {
        if self.token.is_cancelled() {
            State::Cancelled
        } else {
            self.state
        }
    }

    pub fn into_inner(self) -> W {
        self.inner
    }
}

impl<W: Write> Write for CancelWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let room = usize::try_from(u64::MAX - self.written).unwrap_or(usize::MAX);
        let requested = buf.len().min(MAX_WRITE).min(room);
        let result = retry(&self.token, Stage::Write, || {
            if buf.is_empty() {
                return Ok(0);
            }
            if requested == 0 {
                return Err(io::Error::other("writer byte count exhausted"));
            }
            match self.inner.write(&buf[..requested])? {
                0 => Err(ErrorKind::WriteZero.into()),
                n if n > requested => Err(ErrorKind::InvalidData.into()),
                n => Ok(n),
            }
        });
        match &result {
            Ok(0) => (),
            Ok(n) => {
                self.written += *n as u64;
                self.state = State::Dirty;
            }
            Err(e) => self.state = State::Failed(e.kind()),
        }
        result
    }

    fn flush(&mut self) -> io::Result<()> {
        let result = retry(&self.token, Stage::Flush, || self.inner.flush())
            .and_then(|()| check(&self.token, Stage::Flush));
        self.state = match &result {
            Ok(()) => State::Flushed,
            Err(e) => State::Failed(e.kind()),
        };
        result
    }
}

#[derive(Debug)]
pub enum Failure {
    Cancelled(Stage),
    Io(Stage, io::Error),
    Limit,
}

impl Failure {
    fn io(stage: Stage, error: io::Error) -> Self {
        if let Some(cancelled) = error.get_ref().and_then(|e| e.downcast_ref::<Cancelled>()) {
            Self::Cancelled(cancelled.0)
        } else {
            Self::Io(stage, error)
        }
    }
}

#[derive(Debug)]
pub struct CopyError {
    pub read: u64,
    pub written: u64,
    pub kind: Failure,
}

impl fmt::Display for CopyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bytes read, {} written: ", self.read, self.written)?;
        match &self.kind {
            Failure::Cancelled(stage) => Cancelled(*stage).fmt(f),
            Failure::Io(stage, error) => write!(f, "{stage:?} failed: {error}"),
            Failure::Limit => f.write_str("transfer limit exceeded"),
        }
    }
}

impl std::error::Error for CopyError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.kind {
            Failure::Io(_, error) => Some(error),
            Failure::Limit | Failure::Cancelled(_) => None,
        }
    }
}

impl From<transfer::Error> for CopyError {
    fn from(error: transfer::Error) -> Self {
        let kind = match error.kind {
            transfer::ErrorKind::Read(e) => Failure::io(Stage::Read, e),
            transfer::ErrorKind::Write(e) => Failure::io(Stage::Write, e),
            transfer::ErrorKind::Limit => Failure::Limit,
        };
        Self {
            read: error.read,
            written: error.written,
            kind,
        }
    }
}

struct CheckedReader<R> {
    inner: R,
    token: CancelToken,
}

impl<R: Read> Read for CheckedReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        check(&self.token, Stage::Read)?;
        self.inner.read(buf)
    }
}

pub fn copy<R: Read + ?Sized, W: Write + ?Sized>(
    reader: &mut R,
    writer: &mut W,
    limit: u64,
    token: CancelToken,
) -> Result<u64, CopyError> {
    let mut source = CheckedReader {
        inner: reader,
        token: token.clone(),
    };
    let mut sink = CancelWriter::new(writer, token);
    let written = transfer::copy(&mut source, &mut sink, limit)?;
    sink.flush().map_err(|e| CopyError {
        read: written,
        written,
        kind: Failure::io(Stage::Flush, e),
    })?;
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counter_exhaustion_never_loses_an_accepted_byte() -> io::Result<()> {
        let mut writer = CancelWriter::new(Vec::new(), CancelToken::default());
        writer.written = u64::MAX - 1;
        assert_eq!(writer.write(b"ab")?, 1);
        assert_eq!(writer.written(), u64::MAX);
        assert_eq!(writer.write(b"b").unwrap_err().kind(), ErrorKind::Other);
        writer.flush()?;
        assert_eq!(writer.into_inner(), b"a");
        Ok(())
    }
}
