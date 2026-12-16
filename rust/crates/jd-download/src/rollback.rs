use std::fmt;
use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    Metadata,
    Seek,
    Write,
    Flush,
    Truncate,
    Sync,
}

#[derive(Debug)]
pub enum Error {
    Io {
        operation: Operation,
        source: io::Error,
    },
    NotRegularFile,
    Length {
        expected: u64,
        actual: u64,
    },
    Position {
        expected: u64,
        actual: u64,
    },
    StaleCheckpoint {
        expected: u64,
        actual: u64,
    },
    OffsetOverflow,
    AbortRequired,
    Closed,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { operation, source } => write!(f, "{operation:?} failed: {source}"),
            Self::NotRegularFile => f.write_str("expected a regular file"),
            Self::Length { expected, actual } => {
                write!(f, "expected length {expected}, found {actual}")
            }
            Self::Position { expected, actual } => {
                write!(f, "expected cursor {expected}, found {actual}")
            }
            Self::StaleCheckpoint { expected, actual } => {
                write!(f, "expected checkpoint {expected}, found {actual}")
            }
            Self::OffsetOverflow => f.write_str("append would overflow the file offset"),
            Self::AbortRequired => f.write_str("append transaction requires rollback"),
            Self::Closed => f.write_str("append transaction is closed"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<Error> for io::Error {
    fn from(error: Error) -> Self {
        let kind = match &error {
            Error::Io { source, .. } => source.kind(),
            Error::Length { .. } | Error::Position { .. } => io::ErrorKind::InvalidData,
            _ => io::ErrorKind::Other,
        };
        Self::new(kind, error)
    }
}

fn failed(operation: Operation) -> impl FnOnce(io::Error) -> Error {
    move |source| Error::Io { operation, source }
}

fn length(file: &File) -> Result<u64, Error> {
    let metadata = file.metadata().map_err(failed(Operation::Metadata))?;
    if !metadata.is_file() {
        return Err(Error::NotRegularFile);
    }
    Ok(metadata.len())
}

fn require_length(expected: u64, actual: u64) -> Result<(), Error> {
    if expected != actual {
        return Err(Error::Length { expected, actual });
    }
    Ok(())
}

fn check_position(file: &mut File, expected: u64, seek: SeekFrom) -> Result<(), Error> {
    let actual = file.seek(seek).map_err(failed(Operation::Seek))?;
    if actual != expected {
        return Err(Error::Position { expected, actual });
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Decision {
    Resume,
    Ahead { excess: u64 },
    Behind { missing: u64 },
}

#[derive(Debug)]
#[must_use]
pub struct Recovery {
    file: File,
    checkpoint: u64,
    observed: u64,
}

impl Recovery {
    pub fn inspect(file: File, checkpoint: u64) -> Result<Self, Error> {
        let observed = length(&file)?;
        Ok(Self {
            file,
            checkpoint,
            observed,
        })
    }

    #[must_use]
    pub fn decision(&self) -> Decision {
        match self.observed.cmp(&self.checkpoint) {
            std::cmp::Ordering::Less => Decision::Behind {
                missing: self.checkpoint - self.observed,
            },
            std::cmp::Ordering::Equal => Decision::Resume,
            std::cmp::Ordering::Greater => Decision::Ahead {
                excess: self.observed - self.checkpoint,
            },
        }
    }

    pub fn resume(self) -> Result<AppendTransaction, Error> {
        require_length(self.checkpoint, self.observed)?;
        AppendTransaction::begin(self.file, self.checkpoint)
    }

    pub fn discard_tail(self, confirmed_checkpoint: u64) -> Result<AppendTransaction, Error> {
        if confirmed_checkpoint != self.checkpoint {
            return Err(Error::StaleCheckpoint {
                expected: confirmed_checkpoint,
                actual: self.checkpoint,
            });
        }
        if self.observed < self.checkpoint {
            return Err(Error::Length {
                expected: self.checkpoint,
                actual: self.observed,
            });
        }
        let mut pending = AppendTransaction {
            file: Some(self.file),
            baseline: self.checkpoint,
            offset: self.observed,
            abort_only: true,
        };
        AppendTransaction::begin(pending.abort()?, self.checkpoint)
    }
}

#[derive(Debug)]
#[must_use = "explicitly commit or abort; dropping leaves uncheckpointed bytes for recovery"]
pub struct AppendTransaction {
    file: Option<File>,
    baseline: u64,
    offset: u64,
    abort_only: bool,
}

impl AppendTransaction {
    pub fn begin(mut file: File, baseline: u64) -> Result<Self, Error> {
        require_length(baseline, length(&file)?)?;
        check_position(&mut file, baseline, SeekFrom::Start(baseline))?;
        Ok(Self {
            file: Some(file),
            baseline,
            offset: baseline,
            abort_only: false,
        })
    }

    #[must_use]
    pub fn baseline(&self) -> u64 {
        self.baseline
    }

    #[must_use]
    pub fn offset(&self) -> u64 {
        self.offset
    }

    fn active(&mut self) -> Result<&mut File, Error> {
        let file = self.file.as_mut().ok_or(Error::Closed)?;
        if self.abort_only {
            return Err(Error::AbortRequired);
        }
        Ok(file)
    }

    fn checked_tail(&mut self) -> Result<&mut File, Error> {
        let offset = self.offset;
        let file = self.active()?;
        require_length(offset, length(file)?)?;
        check_position(file, offset, SeekFrom::Current(0))?;
        Ok(file)
    }

    pub fn checkpoint(&mut self, previous: u64, end: u64) -> Result<(), Error> {
        self.advance(previous, end, File::sync_all)
    }

    fn advance(
        &mut self,
        previous: u64,
        end: u64,
        sync: fn(&File) -> io::Result<()>,
    ) -> Result<(), Error> {
        self.active()?;
        if previous != self.baseline {
            return Err(Error::StaleCheckpoint {
                expected: previous,
                actual: self.baseline,
            });
        }
        require_length(end, self.offset)?;
        let file = self.checked_tail()?;
        if let Err(source) = sync(file) {
            self.abort_only = true;
            return Err(failed(Operation::Sync)(source));
        }
        self.baseline = end;
        Ok(())
    }

    pub fn commit(&mut self, exact_size: u64) -> Result<File, Error> {
        self.checkpoint(self.baseline, exact_size)?;
        self.file.take().ok_or(Error::Closed)
    }

    pub fn abort(&mut self) -> Result<File, Error> {
        self.rollback(File::sync_all)
    }

    fn rollback(&mut self, sync: fn(&File) -> io::Result<()>) -> Result<File, Error> {
        let file = self.file.as_mut().ok_or(Error::Closed)?;
        self.abort_only = true;
        require_length(self.offset, length(file)?)?;
        if self.offset > self.baseline {
            file.set_len(self.baseline)
                .map_err(failed(Operation::Truncate))?;
            self.offset = self.baseline;
        }
        check_position(file, self.baseline, SeekFrom::Start(self.baseline))?;
        sync(file).map_err(failed(Operation::Sync))?;
        self.file.take().ok_or(Error::Closed)
    }
}

impl Write for AppendTransaction {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.offset
            .checked_add(bytes.len() as u64)
            .ok_or(Error::OffsetOverflow)?;
        let result = self.checked_tail()?.write(bytes);
        match result {
            Ok(0) if !bytes.is_empty() => {
                self.abort_only = true;
                Err(failed(Operation::Write)(io::ErrorKind::WriteZero.into()).into())
            }
            Ok(n) => {
                self.offset += n as u64;
                Ok(n)
            }
            Err(source) => {
                self.abort_only = source.kind() != io::ErrorKind::Interrupted;
                Err(failed(Operation::Write)(source).into())
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Err(source) = self.active()?.flush() {
            self.abort_only = true;
            return Err(failed(Operation::Flush)(source).into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempfile;

    #[test]
    fn failed_sync_cannot_advance_and_rollback_sync_is_retryable() {
        let file = tempfile().unwrap();
        let mut observer = file.try_clone().unwrap();
        let mut tx = AppendTransaction::begin(file, 0).unwrap();
        tx.write_all(b"keep").unwrap();
        tx.checkpoint(0, 4).unwrap();
        tx.write_all(b"discard").unwrap();
        let fail = |_: &File| Err(io::Error::other("injected sync failure"));
        assert!(matches!(
            tx.advance(4, 11, fail),
            Err(Error::Io {
                operation: Operation::Sync,
                ..
            })
        ));
        assert_eq!((tx.baseline(), tx.offset()), (4, 11));
        assert!(matches!(tx.commit(11), Err(Error::AbortRequired)));
        assert!(matches!(
            tx.rollback(fail),
            Err(Error::Io {
                operation: Operation::Sync,
                ..
            })
        ));
        assert_eq!(observer.metadata().unwrap().len(), 4);
        assert_eq!(observer.stream_position().unwrap(), 4);
        assert_eq!((tx.baseline(), tx.offset()), (4, 4));
        assert!(tx.write_all(b"late").is_err());
        assert!(matches!(tx.commit(4), Err(Error::AbortRequired)));
        let mut restored = tx.abort().unwrap();
        assert_eq!(restored.stream_position().unwrap(), 4);
    }
}
