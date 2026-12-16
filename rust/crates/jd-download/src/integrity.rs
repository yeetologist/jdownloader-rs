use sha2::{Digest as _, Sha256};
use std::fmt;
use std::io::{self, Write};
use std::str::FromStr;

const MAX_BYTES: u64 = u64::MAX / 8;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Digest([u8; 32]);

impl Digest {
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl From<[u8; 32]> for Digest {
    fn from(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
}

impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ParseDigestError {
    Length(usize),
    InvalidHex(usize),
}

impl fmt::Display for ParseDigestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Length(n) => write!(f, "expected 64 SHA-256 hex digits, got {n} bytes"),
            Self::InvalidHex(i) => write!(f, "expected lowercase hex at byte {i}"),
        }
    }
}

impl std::error::Error for ParseDigestError {}

impl FromStr for Digest {
    type Err = ParseDigestError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let bytes: &[u8; 64] = text
            .as_bytes()
            .try_into()
            .map_err(|_| ParseDigestError::Length(text.len()))?;
        let digit = |index: usize| match bytes[index] {
            c @ b'0'..=b'9' => Ok(c - b'0'),
            c @ b'a'..=b'f' => Ok(c - b'a' + 10),
            _ => Err(ParseDigestError::InvalidHex(index)),
        };
        let mut output = [0; 32];
        for (i, byte) in output.iter_mut().enumerate() {
            *byte = digit(2 * i)? << 4 | digit(2 * i + 1)?;
        }
        Ok(Self(output))
    }
}

#[derive(Debug)]
pub enum Error {
    InvalidWrite,
    Flush(io::Error),
    Truncated { expected: u64, actual: u64 },
    Excess { expected: u64, observed: u64 },
    Mismatch { expected: Digest, actual: Digest },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidWrite => f.write_str("writer reported more bytes than supplied"),
            Self::Flush(e) => write!(f, "flush failed: {e}"),
            Self::Truncated { expected, actual } => {
                write!(f, "expected {expected} bytes, got {actual}")
            }
            Self::Excess { expected, observed } => {
                write!(f, "expected {expected} bytes, got at least {observed}")
            }
            Self::Mismatch { expected, actual } => {
                write!(f, "expected SHA-256 {expected}, got {actual}")
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Flush(error) => Some(error),
            _ => None,
        }
    }
}

#[must_use]
pub struct HashWriter<W> {
    writer: W,
    hash: Sha256,
    count: u64,
    invalid_write: bool,
}

impl<W: Write> HashWriter<W> {
    pub fn new(writer: W) -> Self {
        Self {
            writer,
            hash: Sha256::new(),
            count: 0,
            invalid_write: false,
        }
    }

    pub fn bytes_hashed(&self) -> u64 {
        self.count
    }

    pub fn finish(mut self, expected_bytes: u64, expected: Digest) -> Result<W, Error> {
        if self.invalid_write {
            return Err(Error::InvalidWrite);
        }
        if self.count < expected_bytes {
            return Err(Error::Truncated {
                expected: expected_bytes,
                actual: self.count,
            });
        }
        if self.count > expected_bytes {
            return Err(Error::Excess {
                expected: expected_bytes,
                observed: self.count,
            });
        }
        let actual = Digest(self.hash.finalize().into());
        if actual != expected {
            return Err(Error::Mismatch { expected, actual });
        }
        loop {
            match self.writer.flush() {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(Error::Flush(e)),
                Ok(()) => return Ok(self.writer),
            }
        }
    }
}

impl<W: Write> Write for HashWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.invalid_write {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if buf.len() as u64 > MAX_BYTES - self.count {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        let n = self.writer.write(buf)?;
        let Some(accepted) = buf.get(..n) else {
            self.invalid_write = true;
            return Err(io::ErrorKind::InvalidData.into());
        };
        self.hash.update(accepted);
        self.count += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}
