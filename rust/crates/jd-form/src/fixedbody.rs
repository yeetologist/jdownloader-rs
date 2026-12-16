use std::fmt;
use std::io::Read;

#[derive(Debug)]
pub enum Error {
    TooLarge { length: u64, limit: usize },
    Truncated { expected: u64, received: u64 },
    Io(std::io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { length, limit } => {
                write!(f, "body length {length} exceeds limit {limit}")
            }
            Self::Truncated { expected, received } => {
                write!(f, "body truncated after {received} of {expected} bytes")
            }
            Self::Io(error) => write!(f, "body read failed: {error}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

pub fn read<R: Read>(reader: &mut R, length: u64, limit: usize) -> Result<Vec<u8>, Error> {
    if u64::try_from(limit).is_ok_and(|limit| length > limit) {
        return Err(Error::TooLarge { length, limit });
    }
    let mut body = Vec::new();
    let mut chunk = [0u8; 8192];
    let mut received = 0u64;
    while received < length {
        let want =
            usize::try_from(length - received).map_or(chunk.len(), |left| left.min(chunk.len()));
        let slot = chunk
            .get_mut(..want)
            .ok_or(Error::TooLarge { length, limit })?;
        match reader.read(slot) {
            Ok(0) => {
                return Err(Error::Truncated {
                    expected: length,
                    received,
                });
            }
            Ok(n) => {
                body.extend_from_slice(slot.get(..n).unwrap_or_default());
                received += n as u64;
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(Error::Io(error)),
        }
    }
    Ok(body)
}
