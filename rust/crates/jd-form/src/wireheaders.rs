use crate::headers::Headers;
use http::header::{CONTENT_LENGTH, TRANSFER_ENCODING};
use http::{HeaderMap, HeaderName, HeaderValue};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidName(String),
    InvalidValue(String),
    Duplicate(String),
    TransferEncoding,
    Capacity,
    InvalidContentLength,
    ContentLengthMismatch { declared: u64, actual: usize },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName(name) => write!(f, "invalid header name {name:?}"),
            Self::InvalidValue(name) => write!(f, "invalid value for header {name:?}"),
            Self::Duplicate(name) => write!(f, "duplicate header {name:?}"),
            Self::TransferEncoding => f.write_str("user-supplied Transfer-Encoding is not allowed"),
            Self::Capacity => f.write_str("too many HTTP headers"),
            Self::InvalidContentLength => f.write_str("Content-Length is not a canonical decimal"),
            Self::ContentLengthMismatch { declared, actual } => write!(
                f,
                "Content-Length {declared} does not match body length {actual}"
            ),
        }
    }
}

impl std::error::Error for Error {}

pub fn validate(headers: &Headers, body_len: usize) -> Result<HeaderMap, Error> {
    let mut map = HeaderMap::try_with_capacity(headers.len()).map_err(|_| Error::Capacity)?;
    for (key, value) in headers.iter() {
        let name = HeaderName::from_bytes(key.as_bytes())
            .map_err(|_| Error::InvalidName(key.to_owned()))?;
        if name == TRANSFER_ENCODING {
            return Err(Error::TransferEncoding);
        }
        let value =
            HeaderValue::from_str(value).map_err(|_| Error::InvalidValue(key.to_owned()))?;
        if map.contains_key(&name) {
            return Err(Error::Duplicate(key.to_owned()));
        }
        map.try_insert(name, value).map_err(|_| Error::Capacity)?;
    }
    if let Some(value) = map.get(CONTENT_LENGTH) {
        let declared = content_length(value.as_bytes())?;
        if u64::try_from(body_len).ok() != Some(declared) {
            return Err(Error::ContentLengthMismatch {
                declared,
                actual: body_len,
            });
        }
    }
    Ok(map)
}

fn content_length(bytes: &[u8]) -> Result<u64, Error> {
    let canonical = match bytes {
        [b'0'] => true,
        [b'1'..=b'9', rest @ ..] => rest.iter().all(u8::is_ascii_digit),
        _ => false,
    };
    if !canonical {
        return Err(Error::InvalidContentLength);
    }
    std::str::from_utf8(bytes)
        .ok()
        .and_then(|text| text.parse().ok())
        .ok_or(Error::InvalidContentLength)
}
