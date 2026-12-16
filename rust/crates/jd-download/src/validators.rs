use http::{
    HeaderMap, HeaderName, HeaderValue, Method, Request, StatusCode,
    header::{
        DATE, ETAG, IF_MATCH, IF_MODIFIED_SINCE, IF_NONE_MATCH, IF_RANGE, IF_UNMODIFIED_SINCE,
        LAST_MODIFIED, RANGE,
    },
};
use httpdate::HttpDate;
use sha2::{Digest, Sha256};
use std::{
    fmt,
    time::{Duration, SystemTime},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ValidatorError {
    UnexpectedStatus(StatusCode),
    Missing(HeaderName),
    Ambiguous(HeaderName),
    Invalid(HeaderName),
    Sensitive(HeaderName),
    WeakTag,
    InsufficientAge,
    NotGet,
    Conflict(HeaderName),
    HeaderCapacity,
    Changed,
    InvalidRecord,
}

impl fmt::Display for ValidatorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedStatus(status) => {
                write!(f, "unexpected representation status: {status}")
            }
            Self::Missing(name) => write!(f, "missing {name}"),
            Self::Ambiguous(name) => write!(f, "multiple {name} fields"),
            Self::Invalid(name) => write!(f, "invalid {name}"),
            Self::Sensitive(name) => write!(f, "cannot retain sensitive {name}"),
            Self::NotGet => f.write_str("range validation requires GET"),
            Self::Conflict(name) => write!(f, "conflicting condition: {name}"),
            Self::HeaderCapacity => f.write_str("no capacity for If-Range"),
            Self::Changed => f.write_str("representation validator changed"),
            Self::InvalidRecord => f.write_str("invalid saved validator"),
            Self::WeakTag => f.write_str("weak entity tag cannot validate a range"),
            Self::InsufficientAge => {
                f.write_str("Last-Modified must precede Date by at least 60 seconds")
            }
        }
    }
}

impl std::error::Error for ValidatorError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EntityTag(HeaderValue);

impl EntityTag {
    pub fn parse(value: &HeaderValue) -> Result<Self, ValidatorError> {
        if value.is_sensitive() {
            return Err(ValidatorError::Sensitive(ETAG));
        }
        let raw = value.as_bytes().trim_ascii();
        let quoted = raw.strip_prefix(b"W/").unwrap_or(raw);
        let [b'"', opaque @ .., b'"'] = quoted else {
            return Err(ValidatorError::Invalid(ETAG));
        };
        if raw.len() > MAX_TAG_BYTES
            || !opaque
                .iter()
                .all(|b| matches!(b, 33 | 35..=126 | 128..=255))
        {
            return Err(ValidatorError::Invalid(ETAG));
        }
        let mut header = HeaderValue::from_bytes(raw).map_err(|_| ValidatorError::Invalid(ETAG))?;
        header.set_sensitive(true);
        Ok(Self(header))
    }

    #[must_use]
    pub fn is_weak(&self) -> bool {
        self.0.as_bytes().starts_with(b"W/")
    }

    #[must_use]
    pub fn as_header(&self) -> &HeaderValue {
        &self.0
    }
}

pub const MAX_TAG_BYTES: usize = 8192;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidDate;

impl fmt::Display for InvalidDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid HTTP date")
    }
}

impl std::error::Error for InvalidDate {}

pub fn parse_date(value: &HeaderValue) -> Result<HttpDate, InvalidDate> {
    let raw = value.to_str().map_err(|_| InvalidDate)?.trim_ascii();
    if let Some((_, tail)) = raw.split_once(", ")
        && tail.len() == 22
        && tail.as_bytes()[9] != b' '
    {
        return Err(InvalidDate);
    }
    raw.parse().map_err(|_| InvalidDate)
}

fn singleton(headers: &HeaderMap, name: HeaderName) -> Result<&HeaderValue, ValidatorError> {
    let mut values = headers.get_all(&name).iter();
    let Some(value) = values.next() else {
        return Err(ValidatorError::Missing(name));
    };
    if values.next().is_some() {
        return Err(ValidatorError::Ambiguous(name));
    }
    if value.is_sensitive() {
        return Err(ValidatorError::Sensitive(name));
    }
    Ok(value)
}

fn date(headers: &HeaderMap, name: HeaderName) -> Result<HttpDate, ValidatorError> {
    parse_date(singleton(headers, name.clone())?).map_err(|_| ValidatorError::Invalid(name))
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Evidence {
    Strong(EntityTag),
    Dated {
        modified: HttpDate,
        served: HttpDate,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Validator(Evidence);

impl Validator {
    pub fn capture(status: StatusCode, headers: &HeaderMap) -> Result<Self, ValidatorError> {
        if !matches!(status, StatusCode::OK | StatusCode::PARTIAL_CONTENT) {
            return Err(ValidatorError::UnexpectedStatus(status));
        }
        if headers.contains_key(ETAG) {
            let tag = EntityTag::parse(singleton(headers, ETAG)?)?;
            if tag.is_weak() {
                return Err(ValidatorError::WeakTag);
            }
            return Ok(Self(Evidence::Strong(tag)));
        }
        let modified = date(headers, LAST_MODIFIED)?;
        let served = date(headers, DATE)?;
        let age = SystemTime::from(served)
            .duration_since(modified.into())
            .unwrap_or_default();
        if age < Duration::from_secs(60) {
            return Err(ValidatorError::InsufficientAge);
        }
        Ok(Self(Evidence::Dated { modified, served }))
    }

    pub fn if_range(&self) -> Result<HeaderValue, ValidatorError> {
        match &self.0 {
            Evidence::Strong(tag) => Ok(tag.as_header().clone()),
            Evidence::Dated { modified, .. } => HeaderValue::from_str(&modified.to_string())
                .map_err(|_| ValidatorError::Invalid(LAST_MODIFIED)),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[must_use]
pub enum Decision {
    Matched,
    Restart(StatusCode),
}

fn position(raw: &str) -> Result<u64, ValidatorError> {
    if !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ValidatorError::Invalid(RANGE));
    }
    raw.parse().map_err(|_| ValidatorError::Invalid(RANGE))
}

fn single_range(headers: &HeaderMap) -> Result<(), ValidatorError> {
    let raw = singleton(headers, RANGE)?
        .to_str()
        .map_err(|_| ValidatorError::Invalid(RANGE))?;
    let (unit, spec) = raw
        .trim_ascii()
        .split_once('=')
        .ok_or(ValidatorError::Invalid(RANGE))?;
    let (start, end) = spec.split_once('-').ok_or(ValidatorError::Invalid(RANGE))?;
    let start = position(start)?;
    if !unit.eq_ignore_ascii_case("bytes") || (!end.is_empty() && position(end)? < start) {
        return Err(ValidatorError::Invalid(RANGE));
    }
    Ok(())
}

impl Validator {
    pub fn attach<B>(&self, request: &mut Request<B>) -> Result<(), ValidatorError> {
        if request.method() != Method::GET {
            return Err(ValidatorError::NotGet);
        }
        let headers = request.headers_mut();
        for name in [
            IF_RANGE,
            IF_MATCH,
            IF_NONE_MATCH,
            IF_MODIFIED_SINCE,
            IF_UNMODIFIED_SINCE,
        ] {
            if headers.contains_key(&name) {
                return Err(ValidatorError::Conflict(name));
            }
        }
        single_range(headers)?;
        headers
            .try_insert(IF_RANGE, self.if_range()?)
            .map_err(|_| ValidatorError::HeaderCapacity)?;
        Ok(())
    }

    pub fn check(
        &self,
        status: StatusCode,
        headers: &HeaderMap,
    ) -> Result<Decision, ValidatorError> {
        match status {
            StatusCode::OK
            | StatusCode::PRECONDITION_FAILED
            | StatusCode::RANGE_NOT_SATISFIABLE => return Ok(Decision::Restart(status)),
            StatusCode::PARTIAL_CONTENT => (),
            _ => return Err(ValidatorError::UnexpectedStatus(status)),
        }
        if matches!(self.0, Evidence::Strong(_)) && !headers.contains_key(ETAG) {
            return Err(ValidatorError::Missing(ETAG));
        }
        let current = Self::capture(status, headers)?;
        match (&self.0, current.0) {
            (Evidence::Strong(saved), Evidence::Strong(now)) if *saved == now => {
                Ok(Decision::Matched)
            }
            (Evidence::Dated { modified, .. }, Evidence::Dated { modified: now, .. })
                if *modified == now =>
            {
                Ok(Decision::Matched)
            }
            _ => Err(ValidatorError::Changed),
        }
    }

    #[must_use]
    pub fn encode(&self) -> String {
        let mut payload = match &self.0 {
            Evidence::Strong(tag) => {
                let mut text = String::from("v1:e:");
                append_hex(&mut text, tag.as_header().as_bytes());
                text
            }
            Evidence::Dated { modified, served } => format!("v1:d:{modified}|{served}"),
        };
        let checksum = Sha256::digest(payload.as_bytes());
        payload.push('#');
        append_hex(&mut payload, &checksum);
        payload
    }

    pub fn decode(record: &str) -> Result<Self, ValidatorError> {
        let invalid = ValidatorError::InvalidRecord;
        if record.len() > MAX_TAG_BYTES * 2 + 70 || !record.is_ascii() {
            return Err(invalid);
        }
        let Some((payload, checksum)) = record.split_once('#') else {
            return Err(invalid);
        };
        if checksum.len() != 64 {
            return Err(invalid);
        }
        let mut headers = HeaderMap::new();
        if let Some(hex) = payload.strip_prefix("v1:e:") {
            if !hex.len().is_multiple_of(2) {
                return Err(invalid);
            }
            let bytes = (0..hex.len())
                .step_by(2)
                .map(|index| u8::from_str_radix(&hex[index..index + 2], 16))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| ValidatorError::InvalidRecord)?;
            headers.insert(
                ETAG,
                HeaderValue::from_bytes(&bytes).map_err(|_| ValidatorError::InvalidRecord)?,
            );
        } else if let Some((modified, served)) = payload
            .strip_prefix("v1:d:")
            .and_then(|s| s.split_once('|'))
        {
            headers.insert(
                LAST_MODIFIED,
                modified
                    .parse()
                    .map_err(|_| ValidatorError::InvalidRecord)?,
            );
            headers.insert(
                DATE,
                served.parse().map_err(|_| ValidatorError::InvalidRecord)?,
            );
        } else {
            return Err(invalid);
        }
        let saved =
            Self::capture(StatusCode::OK, &headers).map_err(|_| ValidatorError::InvalidRecord)?;
        if saved.encode() != record {
            return Err(invalid);
        }
        Ok(saved)
    }
}

fn append_hex(text: &mut String, bytes: &[u8]) {
    const HEX: &[u8] = b"0123456789abcdef";
    for &byte in bytes {
        text.push(char::from(HEX[usize::from(byte >> 4)]));
        text.push(char::from(HEX[usize::from(byte & 15)]));
    }
}
