use sha2::{Digest, Sha256};
use std::fmt;
use std::io::{self, Read, Write};
use std::path::Path;
use tempfile::NamedTempFile;

#[derive(Debug)]
pub enum Error {
    Create(io::Error),
    Read(io::Error),
    Write(io::Error),
    NotEmpty,
    DigestMismatch,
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
            Self::Read(e) => write!(f, "cannot read prefix: {e}"),
            Self::Write(e) => write!(f, "cannot stage prefix: {e}"),
            Self::NotEmpty => f.write_str("prefix requires an empty stage"),
            Self::DigestMismatch => f.write_str("prefix SHA-256 mismatch"),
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
            | Self::Read(e)
            | Self::Write(e)
            | Self::Flush(e)
            | Self::Sync(e)
            | Self::Inspect(e)
            | Self::Abort(e) => Some(e),
            Self::NotEmpty
            | Self::DigestMismatch
            | Self::Limit { .. }
            | Self::Poisoned
            | Self::Length { .. } => None,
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

    pub fn preallocate(&mut self, len: u64) -> Result<(), Error> {
        if self.written != 0 && !self.poisoned {
            self.poisoned = true;
            return Err(Error::NotEmpty);
        }
        self.begin(len)?;
        retry(|| crate::space::preallocate(self.file.as_file(), len)).map_err(Error::Create)?;
        self.poisoned = false;
        Ok(())
    }

    fn begin(&mut self, attempted: u64) -> Result<(), Error> {
        if self.poisoned {
            return Err(Error::Poisoned);
        }
        self.poisoned = true;
        if attempted > self.max_len - self.written {
            return Err(Error::Limit {
                max_len: self.max_len,
                attempted,
                written: self.written,
            });
        }
        Ok(())
    }

    pub fn copy_prefix<R: Read + ?Sized>(
        &mut self,
        reader: &mut R,
        len: u64,
        expected_sha256: [u8; 32],
    ) -> Result<(), Error> {
        self.begin(len)?;
        if self.written != 0 {
            return Err(Error::NotEmpty);
        }
        let mut hash = Sha256::new();
        let mut buf = [0; 8192];
        while self.written < len {
            let want = usize::try_from(len - self.written).map_or(buf.len(), |n| n.min(buf.len()));
            let n = retry(|| reader.read(&mut buf[..want])).map_err(Error::Read)?;
            if n == 0 {
                return Err(Error::Length {
                    expected: len,
                    actual: self.written,
                });
            }
            if n > want {
                return Err(Error::Read(io::ErrorKind::InvalidData.into()));
            }
            hash.update(&buf[..n]);
            let mut pending = &buf[..n];
            while !pending.is_empty() {
                let count = self.append(pending).map_err(Error::Write)?;
                pending = &pending[count..];
            }
        }
        if hash.finalize()[..] != expected_sha256 {
            return Err(Error::DigestMismatch);
        }
        self.poisoned = false;
        Ok(())
    }

    fn append(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = retry(|| self.file.write(buf))?;
        if n == 0 && !buf.is_empty() {
            return Err(io::ErrorKind::WriteZero.into());
        }
        self.written += n as u64;
        Ok(n)
    }

    pub fn seal(mut self, expected: u64) -> Result<NamedTempFile, Error> {
        if self.poisoned {
            return Err(Error::Poisoned);
        }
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
        self.begin(buf.len() as u64).map_err(io::Error::other)?;
        let n = self.append(buf)?;
        self.poisoned = false;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.begin(0).map_err(io::Error::other)?;
        let result = retry(|| self.file.flush());
        self.poisoned = result.is_err();
        result
    }
}
