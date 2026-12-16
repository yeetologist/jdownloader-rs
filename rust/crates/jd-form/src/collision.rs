use std::fmt;

pub const MAX_TOKEN: usize = 70;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    MissingDashes,
    Empty,
    TooLong(usize),
    InvalidByte { index: usize, byte: u8 },
    Collision { part: usize, offset: usize },
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingDashes => formatter.write_str("delimiter does not start with --"),
            Self::Empty => formatter.write_str("boundary token is empty"),
            Self::TooLong(length) => {
                write!(
                    formatter,
                    "boundary token has {length} bytes, maximum {MAX_TOKEN}"
                )
            }
            Self::InvalidByte { index, byte } => {
                write!(
                    formatter,
                    "boundary token byte {byte:#04x} at {index} is not allowed"
                )
            }
            Self::Collision { part, offset } => {
                write!(
                    formatter,
                    "boundary appears in part {part} at byte {offset}"
                )
            }
        }
    }
}

impl std::error::Error for Error {}

fn allowed(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'\'' | b'+' | b'_' | b'-' | b'.')
}

pub fn validate(boundary: &str, parts: &[&[u8]]) -> Result<(), Error> {
    let token = boundary
        .as_bytes()
        .strip_prefix(b"--")
        .ok_or(Error::MissingDashes)?;
    if token.is_empty() {
        return Err(Error::Empty);
    }
    if token.len() > MAX_TOKEN {
        return Err(Error::TooLong(token.len()));
    }
    if let Some(index) = token.iter().position(|&byte| !allowed(byte)) {
        return Err(Error::InvalidByte {
            index,
            byte: token[index],
        });
    }
    for (part, bytes) in parts.iter().enumerate() {
        if let Some(offset) = bytes
            .windows(token.len())
            .position(|window| window == token)
        {
            return Err(Error::Collision { part, offset });
        }
    }
    Ok(())
}
