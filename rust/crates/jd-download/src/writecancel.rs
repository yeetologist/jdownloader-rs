use jd_form::cancel::CancelToken;
use std::fmt;
use std::io::{self, ErrorKind, Write};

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
