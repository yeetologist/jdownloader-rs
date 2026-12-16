use std::fmt;
use std::io::{self, Read, Write};

#[derive(Debug)]
pub struct Error {
    pub read: u64,
    pub written: u64,
    pub kind: ErrorKind,
}

#[derive(Debug)]
pub enum ErrorKind {
    Read(io::Error),
    Write(io::Error),
    Limit,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bytes read, {} written: ", self.read, self.written)?;
        match &self.kind {
            ErrorKind::Read(error) => write!(f, "read failed: {error}"),
            ErrorKind::Write(error) => write!(f, "write failed: {error}"),
            ErrorKind::Limit => f.write_str("transfer limit exceeded"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.kind {
            ErrorKind::Read(error) | ErrorKind::Write(error) => Some(error),
            ErrorKind::Limit => None,
        }
    }
}

fn retry(max: usize, mut operation: impl FnMut() -> io::Result<usize>) -> io::Result<usize> {
    loop {
        match operation() {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Ok(n) if n > max => return Err(io::ErrorKind::InvalidData.into()),
            result => return result,
        }
    }
}

pub fn copy<R: Read, W: Write>(reader: &mut R, writer: &mut W, limit: u64) -> Result<u64, Error> {
    let mut buf = [0; 8192];
    let mut written = 0;
    loop {
        let remaining = limit - written;
        let want = usize::try_from(remaining.max(1)).map_or(buf.len(), |n| n.min(buf.len()));
        let n = retry(want, || reader.read(&mut buf[..want])).map_err(|error| Error {
            read: written,
            written,
            kind: ErrorKind::Read(error),
        })?;
        if n == 0 {
            return Ok(written);
        }
        let read = written.saturating_add(n as u64);
        if remaining == 0 {
            return Err(Error {
                read,
                written,
                kind: ErrorKind::Limit,
            });
        }
        let mut pending = &buf[..n];
        while !pending.is_empty() {
            let failure = |error| Error {
                read,
                written,
                kind: ErrorKind::Write(error),
            };
            let size = retry(pending.len(), || writer.write(pending)).map_err(failure)?;
            if size == 0 {
                return Err(failure(io::ErrorKind::WriteZero.into()));
            }
            written += size as u64;
            pending = &pending[size..];
        }
    }
}
