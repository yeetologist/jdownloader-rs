use std::fmt;
use std::io::{self, Read};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub head: usize,
    pub encoded: usize,
    pub decoded: usize,
    pub ratio: usize,
}

#[derive(Debug)]
pub enum Error {
    Head { size: usize, limit: usize },
    Encoded { size: usize, limit: usize },
    Decoded { size: usize, limit: usize },
    Ratio { decoded: usize, limit: usize },
    Body { limit: usize },
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Head { size, limit } => {
                write!(f, "response head of {size} bytes exceeds {limit}")
            }
            Self::Encoded { size, limit } => {
                write!(f, "encoded body of {size} bytes exceeds {limit}")
            }
            Self::Decoded { size, limit } => {
                write!(f, "decoded body of {size} bytes exceeds {limit}")
            }
            Self::Ratio { decoded, limit } => {
                write!(
                    f,
                    "decoded body of {decoded} bytes exceeds ratio limit {limit}"
                )
            }
            Self::Body { limit } => write!(f, "body exceeds {limit} bytes"),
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

impl Limits {
    pub fn check(&self, head: usize, encoded: usize, decoded: usize) -> Result<(), Error> {
        if head > self.head {
            return Err(Error::Head {
                size: head,
                limit: self.head,
            });
        }
        if encoded > self.encoded {
            return Err(Error::Encoded {
                size: encoded,
                limit: self.encoded,
            });
        }
        if decoded > self.decoded {
            return Err(Error::Decoded {
                size: decoded,
                limit: self.decoded,
            });
        }
        let limit = encoded.saturating_mul(self.ratio);
        if decoded > limit {
            return Err(Error::Ratio { decoded, limit });
        }
        Ok(())
    }

    #[must_use]
    pub fn output_limit(&self, encoded: usize) -> usize {
        encoded.saturating_mul(self.ratio).min(self.decoded)
    }
}

pub fn collect<R: Read>(mut reader: R, limit: usize) -> Result<Vec<u8>, Error> {
    let mut body = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let read = match reader.read(&mut chunk) {
            Ok(0) => return Ok(body),
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(Error::Io(error)),
        };
        if read > limit.saturating_sub(body.len()) {
            return Err(Error::Body { limit });
        }
        body.extend_from_slice(chunk.get(..read).unwrap_or_default());
    }
}
