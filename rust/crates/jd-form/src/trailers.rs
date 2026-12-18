use crate::responseheaders::ResponseHeaders;
use http::{HeaderName, HeaderValue};
use std::fmt;
use std::io::{BufRead, ErrorKind, Read};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Truncated,
    TooLarge,
    Malformed,
    Forbidden,
    Io(ErrorKind),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => f.write_str("trailer section truncated"),
            Self::TooLarge => f.write_str("trailer section exceeds limit"),
            Self::Malformed => f.write_str("malformed trailer line"),
            Self::Forbidden => f.write_str("forbidden trailer field"),
            Self::Io(kind) => write!(f, "trailer read failed: {kind}"),
        }
    }
}

impl std::error::Error for Error {}

fn append(block: &mut String, line: &[u8]) -> Result<(), Error> {
    let colon = line
        .iter()
        .position(|&b| b == b':')
        .ok_or(Error::Malformed)?;
    let name = &line[..colon];
    let value = &line[colon + 1..];
    let key = HeaderName::from_bytes(name).map_err(|_| Error::Malformed)?;
    if matches!(
        key.as_str(),
        "content-length"
            | "transfer-encoding"
            | "host"
            | "connection"
            | "trailer"
            | "te"
            | "upgrade"
            | "keep-alive"
            | "proxy-connection"
    ) {
        return Err(Error::Forbidden);
    }
    HeaderValue::from_bytes(value).map_err(|_| Error::Malformed)?;
    block.extend(name.iter().copied().map(char::from));
    block.push_str(": ");
    block.extend(value.iter().copied().map(char::from));
    block.push('\n');
    Ok(())
}

pub fn read<R: BufRead>(reader: &mut R, limit: usize) -> Result<ResponseHeaders, Error> {
    let mut bounded = reader.take(limit as u64);
    let mut block = String::new();
    let mut line = Vec::new();
    loop {
        line.clear();
        bounded
            .read_until(b'\n', &mut line)
            .map_err(|error| Error::Io(error.kind()))?;
        if !line.ends_with(b"\n") {
            return Err(if bounded.limit() == 0 {
                Error::TooLarge
            } else {
                Error::Truncated
            });
        }
        let field = line.strip_suffix(b"\r\n").ok_or(Error::Malformed)?;
        if field.is_empty() {
            return Ok(ResponseHeaders::parse(&block));
        }
        append(&mut block, field)?;
    }
}
