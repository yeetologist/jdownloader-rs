use sha2::{Digest as _, Sha256};
use std::fmt;
use std::io::{self, Read, Write};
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
    TooLong(u64),
    Read { hashed: u64, source: io::Error },
    InvalidWrite,
    Flush(io::Error),
    Truncated { expected: u64, actual: u64 },
    Excess { expected: u64, observed: u64 },
    Mismatch { expected: Digest, actual: Digest },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong(n) => write!(f, "{n} bytes exceeds SHA-256 length limit"),
            Self::Read { hashed, source } => {
                write!(f, "read failed after hashing {hashed} bytes: {source}")
            }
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
            Self::Flush(error) | Self::Read { source: error, .. } => Some(error),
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

    pub fn with_prefix<R: Read + ?Sized>(
        writer: W,
        prefix: &mut R,
        length: u64,
    ) -> Result<Self, Error> {
        check_length(length)?;
        let mut state = Self::new(writer);
        let mut buffer = [0; 8192];
        while state.count < length {
            let remaining = length - state.count;
            let wanted = usize::try_from(remaining).map_or(buffer.len(), |n| n.min(buffer.len()));
            let chunk = read_chunk(prefix, &mut buffer[..wanted], state.count)?;
            if chunk.is_empty() {
                return Err(Error::Truncated {
                    expected: length,
                    actual: state.count,
                });
            }
            state.absorb(chunk);
        }
        Ok(state)
    }

    fn absorb(&mut self, bytes: &[u8]) {
        self.hash.update(bytes);
        self.count += bytes.len() as u64;
    }

    pub fn bytes_hashed(&self) -> u64 {
        self.count
    }

    pub fn finish(self, expected_bytes: u64, expected: Digest) -> Result<W, Error> {
        self.complete(expected_bytes, Some(expected))
            .map(|(writer, _)| writer)
    }

    pub fn complete(
        mut self,
        expected_bytes: u64,
        expected: Option<Digest>,
    ) -> Result<(W, Digest), Error> {
        if self.invalid_write {
            return Err(Error::InvalidWrite);
        }
        check_length(expected_bytes)?;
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
        if let Some(expected) = expected
            && actual != expected
        {
            return Err(Error::Mismatch { expected, actual });
        }
        loop {
            match self.writer.flush() {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(Error::Flush(e)),
                Ok(()) => return Ok((self.writer, actual)),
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
        self.absorb(accepted);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}

fn check_length(length: u64) -> Result<(), Error> {
    if length > MAX_BYTES {
        Err(Error::TooLong(length))
    } else {
        Ok(())
    }
}

fn read_chunk<'a, R: Read + ?Sized>(
    reader: &mut R,
    buffer: &'a mut [u8],
    hashed: u64,
) -> Result<&'a [u8], Error> {
    loop {
        match reader.read(buffer) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(source) => return Err(Error::Read { hashed, source }),
            Ok(n) => {
                return buffer.get(..n).ok_or_else(|| Error::Read {
                    hashed,
                    source: io::ErrorKind::InvalidData.into(),
                });
            }
        }
    }
}

pub fn verify<R: Read + ?Sized>(
    reader: &mut R,
    expected_bytes: u64,
    expected: Digest,
) -> Result<(), Error> {
    let state = HashWriter::with_prefix(io::sink(), reader, expected_bytes)?;
    if !read_chunk(reader, &mut [0], expected_bytes)?.is_empty() {
        return Err(Error::Excess {
            expected: expected_bytes,
            observed: expected_bytes + 1,
        });
    }
    state.finish(expected_bytes, expected)?;
    Ok(())
}
