use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    TooShort,
    SplitSurrogate,
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort => formatter.write_str("boundary shorter than two UTF-16 units"),
            Self::SplitSurrogate => formatter.write_str("boundary prefix splits a surrogate pair"),
        }
    }
}

impl std::error::Error for Error {}

pub fn content_type(encoding: &str, boundary: &str) -> Result<String, Error> {
    let mut units = 0;
    for (index, character) in boundary.char_indices() {
        if units == 2 {
            return Ok(format!("{encoding}; boundary={}", &boundary[index..]));
        }
        units += character.len_utf16();
        if units > 2 {
            return Err(Error::SplitSurrogate);
        }
    }
    if units == 2 {
        Ok(format!("{encoding}; boundary="))
    } else {
        Err(Error::TooShort)
    }
}

#[must_use]
pub fn closing(boundary: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(boundary.len() + 4);
    bytes.extend_from_slice(boundary.as_bytes());
    bytes.extend_from_slice(b"--\r\n");
    bytes
}
