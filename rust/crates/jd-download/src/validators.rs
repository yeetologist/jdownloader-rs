use http::{
    HeaderMap, HeaderName, HeaderValue, StatusCode,
    header::{DATE, ETAG, LAST_MODIFIED},
};
use httpdate::HttpDate;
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
