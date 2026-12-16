use crate::{
    bodymode::{self, Mode},
    brotlidecode, chunked, deflate, fixedbody, gzip,
    limits::{self, Limits},
    redirect::Method,
    response::{self, Response},
    responseheaders::ResponseHeaders,
    streamhead,
};
use std::io::BufRead;

#[derive(Debug)]
pub enum Error {
    Head(streamhead::Error),
    Status(response::Error),
    Framing,
    Encoding,
    Fixed(fixedbody::Error),
    Chunked(chunked::Error),
    Limit(limits::Error),
    Gzip(gzip::Error),
    Deflate(deflate::Error),
    Brotli(brotlidecode::Error),
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Framing => f.write_str("invalid or ambiguous response framing"),
            Self::Encoding => f.write_str("unsupported content encoding"),
            Self::Head(e) => e.fmt(f),
            Self::Status(e) => e.fmt(f),
            Self::Fixed(e) => e.fmt(f),
            Self::Chunked(e) => e.fmt(f),
            Self::Limit(e) => e.fmt(f),
            Self::Gzip(e) => e.fmt(f),
            Self::Deflate(e) => e.fmt(f),
            Self::Brotli(e) => e.fmt(f),
        }
    }
}
impl std::error::Error for Error {}

fn framing(headers: &ResponseHeaders, method: Method, status: i32) -> Result<Mode, Error> {
    let length = match headers.all("Content-Length") {
        [] => None,
        [s] if s.bytes().all(|b| b.is_ascii_digit()) => {
            Some(s.parse().map_err(|_| Error::Framing)?)
        }
        _ => return Err(Error::Framing),
    };
    let chunked = match headers.all("Transfer-Encoding") {
        [] => false,
        [s] if s.eq_ignore_ascii_case("chunked") && length.is_none() => true,
        _ => return Err(Error::Framing),
    };
    if matches!(status, 100..=199 | 204 | 304) {
        return Ok(Mode::Empty);
    }
    Ok(bodymode::mode(method, status, length, chunked))
}

pub(crate) fn head<R: BufRead>(
    reader: &mut R,
    method: Method,
    limits: Limits,
) -> Result<(Response, ResponseHeaders, Mode, usize), Error> {
    let head = streamhead::read(reader, limits.head).map_err(Error::Head)?;
    let (response, remaining) = response::parse_head(&head).map_err(Error::Status)?;
    if !remaining.is_empty() || !(100..=599).contains(&response.status) {
        return Err(Error::Framing);
    }
    let headers = ResponseHeaders::parse(&response.header_block);
    let mode = framing(&headers, method, response.status)?;
    Ok((response, headers, mode, head.len()))
}

pub fn replay<R: BufRead>(
    reader: &mut R,
    method: Method,
    limits: Limits,
) -> Result<Response, Error> {
    let (mut response, headers, mode, head_len) = head(reader, method, limits)?;
    let encoded = match mode {
        Mode::Empty => return Ok(response),
        Mode::Fixed(n) => fixedbody::read(reader, n, limits.encoded).map_err(Error::Fixed)?,
        Mode::UntilEof => limits::collect(reader, limits.encoded).map_err(Error::Limit)?,
        Mode::Chunked => {
            let wire = limits::collect(reader, limits.encoded).map_err(Error::Limit)?;
            chunked::decode(&wire, limits.encoded).map_err(Error::Chunked)?
        }
    };
    let size = encoded.len();
    let max = limits.output_limit(size);
    let encoding = match headers.all("Content-Encoding") {
        [] => String::new(),
        [s] => s.to_ascii_lowercase(),
        _ => return Err(Error::Encoding),
    };
    response.body = match encoding.as_str() {
        "" | "identity" | "none" => encoded,
        "gzip" | "x-gzip" => gzip::decode(&encoded, max).map_err(Error::Gzip)?,
        "deflate" | "x-deflate" => deflate::decode(&encoded, max).map_err(Error::Deflate)?,
        "br" => brotlidecode::decode(&encoded, max).map_err(Error::Brotli)?,
        _ => return Err(Error::Encoding),
    };
    limits
        .check(head_len, size, response.body.len())
        .map_err(Error::Limit)?;
    Ok(response)
}
