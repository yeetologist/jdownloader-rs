use std::fmt;
use std::io::{self, Write};
use std::path::Path;
use tempfile::NamedTempFile;

#[derive(Debug)]
pub enum Error {
    Create(io::Error),
    Limit {
        max_len: u64,
        attempted: u64,
        written: u64,
    },
    Poisoned,
    Length {
        expected: u64,
        actual: u64,
    },
    Flush(io::Error),
    Sync(io::Error),
    Inspect(io::Error),
    Abort(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Create(e) => write!(f, "cannot create stage: {e}"),
            Self::Limit {
                max_len,
                attempted,
                written,
            } => write!(
                f,
                "cannot append {attempted} bytes to {written} staged bytes with limit {max_len}"
            ),
            Self::Poisoned => f.write_str("stage unusable after failure"),
            Self::Length { expected, actual } => {
                write!(f, "expected {expected} bytes, staged {actual}")
            }
            Self::Flush(e) => write!(f, "cannot flush stage: {e}"),
            Self::Sync(e) => write!(f, "cannot sync stage: {e}"),
            Self::Inspect(e) => write!(f, "cannot inspect stage: {e}"),
            Self::Abort(e) => write!(f, "cannot remove stage: {e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Create(e)
            | Self::Flush(e)
            | Self::Sync(e)
            | Self::Inspect(e)
            | Self::Abort(e) => Some(e),
            Self::Limit { .. } | Self::Poisoned | Self::Length { .. } => None,
        }
    }
}

fn retry<T>(mut operation: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    loop {
        match operation() {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => (),
            result => return result,
        }
    }
}

pub struct Stage {
    file: NamedTempFile,
    max_len: u64,
    written: u64,
    poisoned: bool,
}

impl Stage {
    pub fn new(dir: &Path, max_len: u64) -> Result<Self, Error> {
        if dir.as_os_str().is_empty() {
            return Err(Error::Create(io::ErrorKind::InvalidInput.into()));
        }
        let file = NamedTempFile::new_in(dir).map_err(Error::Create)?;
        Ok(Self {
            file,
            max_len,
            written: 0,
            poisoned: false,
        })
    }

    #[must_use]
    pub fn progress(&self) -> u64 {
        self.written
    }

    #[must_use]
    pub fn is_poisoned(&self) -> bool {
        self.poisoned
    }

    fn check(&self, attempted: u64) -> Result<(), Error> {
        if self.poisoned {
            return Err(Error::Poisoned);
        }
        if attempted > self.max_len - self.written {
            return Err(Error::Limit {
                max_len: self.max_len,
                attempted,
                written: self.written,
            });
        }
        Ok(())
    }

    pub fn seal(mut self, expected: u64) -> Result<NamedTempFile, Error> {
        self.check(0)?;
        if self.written != expected {
            return Err(Error::Length {
                expected,
                actual: self.written,
            });
        }
        self.flush().map_err(Error::Flush)?;
        retry(|| self.file.as_file().sync_all()).map_err(Error::Sync)?;
        let actual = retry(|| self.file.reopen()?.metadata())
            .map_err(Error::Inspect)?
            .len();
        if actual != expected {
            return Err(Error::Length { expected, actual });
        }
        Ok(self.file)
    }

    pub fn abort(self) -> Result<(), Error> {
        self.file.close().map_err(Error::Abort)
    }
}

impl Write for Stage {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if let Err(e) = self.check(buf.len() as u64) {
            self.poisoned = true;
            return Err(io::Error::other(e));
        }
        if buf.is_empty() {
            return Ok(0);
        }
        self.poisoned = true;
        let n = retry(|| self.file.write(buf))?;
        if n == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        self.written += n as u64;
        self.poisoned = false;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.check(0).map_err(io::Error::other)?;
        let result = retry(|| self.file.flush());
        self.poisoned = result.is_err();
        result
    }
}
