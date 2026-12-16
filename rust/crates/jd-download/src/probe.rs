use crate::{
    contentrange::{self, Decision, Request},
    validators::{Validator, ValidatorError},
};
use http::{
    HeaderMap, HeaderValue, StatusCode,
    header::{ACCEPT_ENCODING, RANGE},
};
use std::{
    fmt,
    io::{self, Read},
};

pub type Body = Box<dyn Read + Send>;
pub type Response = http::Response<Body>;

pub enum Probe {
    Full(Response),
    Ranges { total: u64, validator: Validator },
}

#[derive(Debug)]
pub enum Error {
    Fetch,
    Range(contentrange::Error),
    Validator(ValidatorError),
    UnexpectedStatus(StatusCode),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fetch => f.write_str("download request failed"),
            Self::Range(error) => error.fmt(f),
            Self::Validator(error) => error.fmt(f),
            Self::UnexpectedStatus(status) => {
                write!(f, "expected full response, received {status}")
            }
        }
    }
}

impl std::error::Error for Error {}

pub fn probe(mut fetch: impl FnMut(&HeaderMap) -> io::Result<Response>) -> Result<Probe, Error> {
    let mut headers = HeaderMap::new();
    headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
    headers.insert(RANGE, HeaderValue::from_static("bytes=0-0"));
    let mut response = fetch(&headers).map_err(|_| Error::Fetch)?;
    let request = Request {
        start: 0,
        end_inclusive: Some(0),
        expected_total: None,
    };
    let status = response.status();
    match request
        .decide(status, response.headers())
        .map_err(Error::Range)?
    {
        Decision::Restart { .. } => return Ok(Probe::Full(response)),
        Decision::Append(segment) => {
            let delivered = io::copy(&mut response.body_mut().take(2), &mut io::sink())
                .map_err(|_| Error::Fetch)?;
            segment.check_delivered(delivered).map_err(Error::Range)?;
            match Validator::capture(status, response.headers()) {
                Ok(validator) => {
                    if let Some(total) = segment.total() {
                        return Ok(Probe::Ranges { total, validator });
                    }
                }
                Err(
                    ValidatorError::WeakTag
                    | ValidatorError::Missing(_)
                    | ValidatorError::InsufficientAge,
                ) => (),
                Err(error) => return Err(Error::Validator(error)),
            }
        }
        Decision::VerifyExisting { total: 0 } => (),
        _ => return Err(Error::UnexpectedStatus(status)),
    }
    drop(response);
    headers.remove(RANGE);
    let full = fetch(&headers).map_err(|_| Error::Fetch)?;
    if full.status() != StatusCode::OK {
        return Err(Error::UnexpectedStatus(full.status()));
    }
    request
        .decide(full.status(), full.headers())
        .map_err(Error::Range)?;
    Ok(Probe::Full(full))
}
