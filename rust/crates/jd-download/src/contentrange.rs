use http::{
    HeaderMap, HeaderName, HeaderValue, StatusCode,
    header::{CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, TRANSFER_ENCODING},
};
use std::{fmt, str::FromStr};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentRange {
    Satisfied(Segment),
    Unsatisfied { total: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    offset: u64,
    next_offset: u64,
    total: Option<u64>,
}

impl Segment {
    #[must_use]
    pub fn offset(self) -> u64 {
        self.offset
    }

    #[must_use]
    pub fn end_inclusive(self) -> u64 {
        self.next_offset - 1
    }

    #[must_use]
    pub fn next_offset(self) -> u64 {
        self.next_offset
    }

    #[must_use]
    pub fn length(self) -> u64 {
        self.next_offset - self.offset
    }

    #[must_use]
    pub fn total(self) -> Option<u64> {
        self.total
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    Syntax,
    Overflow,
    Reversed,
    OutsideTotal,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Syntax => "invalid byte Content-Range syntax",
            Self::Overflow => "byte count or next offset exceeds u64",
            Self::Reversed => "range ends before it starts",
            Self::OutsideTotal => "range extends beyond representation length",
        })
    }
}

impl std::error::Error for ParseError {}

fn decimal(text: &str) -> Result<u64, ParseError> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ParseError::Syntax);
    }
    text.parse().map_err(|_| ParseError::Overflow)
}

impl TryFrom<&HeaderValue> for ContentRange {
    type Error = ParseError;

    fn try_from(value: &HeaderValue) -> Result<Self, Self::Error> {
        value.to_str().map_err(|_| ParseError::Syntax)?.parse()
    }
}

impl FromStr for ContentRange {
    type Err = ParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let (unit, spec) = value
            .trim_matches([' ', '\t'])
            .split_once(' ')
            .ok_or(ParseError::Syntax)?;
        if !unit.eq_ignore_ascii_case("bytes") {
            return Err(ParseError::Syntax);
        }
        let (interval, size) = spec.split_once('/').ok_or(ParseError::Syntax)?;
        if interval == "*" {
            return Ok(Self::Unsatisfied {
                total: decimal(size)?,
            });
        }
        let (first, last) = interval.split_once('-').ok_or(ParseError::Syntax)?;
        let offset = decimal(first)?;
        let end = decimal(last)?;
        let total = match size {
            "*" => None,
            _ => Some(decimal(size)?),
        };
        if end < offset {
            return Err(ParseError::Reversed);
        }
        if total.is_some_and(|size| end >= size) {
            return Err(ParseError::OutsideTotal);
        }
        let next_offset = end.checked_add(1).ok_or(ParseError::Overflow)?;
        Ok(Self::Satisfied(Segment {
            offset,
            next_offset,
            total,
        }))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Request {
    pub start: u64,
    pub end_inclusive: Option<u64>,
    pub expected_total: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Append(Segment),
    Restart { length: Option<u64> },
    VerifyExisting { total: u64 },
    PastEnd { total: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    ReversedRequest,
    Status(StatusCode),
    Repeated(HeaderName),
    Malformed(HeaderName),
    UnsupportedCoding(HeaderName),
    Multipart,
    AmbiguousLength,
    MissingRange,
    UnexpectedRange,
    Range(ParseError),
    StillSatisfiable,
    StartMismatch {
        expected: u64,
        reported: u64,
    },
    EndMismatch {
        expected: u64,
        reported: u64,
    },
    TotalMismatch {
        expected: u64,
        reported: Option<u64>,
    },
    LengthMismatch {
        expected: u64,
        reported: u64,
    },
    DeliveryMismatch {
        expected: u64,
        actual: u64,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReversedRequest => f.write_str("requested end precedes start"),
            Self::Status(status) => write!(f, "unexpected download status {status}"),
            Self::Repeated(name) => write!(f, "repeated {name}"),
            Self::Malformed(name) => write!(f, "malformed {name}"),
            Self::UnsupportedCoding(name) => write!(f, "unsupported coding in {name}"),
            Self::Multipart => f.write_str("multipart response to a single range"),
            Self::AmbiguousLength => {
                f.write_str("both Transfer-Encoding and Content-Length present")
            }
            Self::MissingRange => f.write_str("missing Content-Range"),
            Self::UnexpectedRange => f.write_str("Content-Range conflicts with status"),
            Self::Range(error) => error.fmt(f),
            Self::StillSatisfiable => f.write_str("416 for a start inside the representation"),
            Self::StartMismatch { expected, reported } => {
                write!(f, "expected start {expected}, got {reported}")
            }
            Self::EndMismatch { expected, reported } => {
                write!(f, "expected end {expected}, got {reported}")
            }
            Self::TotalMismatch { expected, reported } => {
                write!(f, "expected total {expected}, got {reported:?}")
            }
            Self::LengthMismatch { expected, reported } => {
                write!(f, "expected Content-Length {expected}, got {reported}")
            }
            Self::DeliveryMismatch { expected, actual } => {
                write!(f, "expected {expected} bytes, received {actual}")
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Range(error) => Some(error),
            _ => None,
        }
    }
}

impl Segment {
    pub fn check_delivered(self, actual: u64) -> Result<u64, Error> {
        let expected = self.length();
        if actual != expected {
            return Err(Error::DeliveryMismatch { expected, actual });
        }
        Ok(self.next_offset)
    }
}

impl Request {
    pub fn decide(self, status: StatusCode, headers: &HeaderMap) -> Result<Decision, Error> {
        if self.end_inclusive.is_some_and(|end| end < self.start) {
            return Err(Error::ReversedRequest);
        }
        if !matches!(
            status,
            StatusCode::OK | StatusCode::PARTIAL_CONTENT | StatusCode::RANGE_NOT_SATISFIABLE
        ) {
            return Err(Error::Status(status));
        }
        let length = response_length(headers)?;
        let range = single(headers, CONTENT_RANGE)?;
        if status == StatusCode::OK {
            if range.is_some() {
                return Err(Error::UnexpectedRange);
            }
            return Ok(Decision::Restart { length });
        }
        let range = range
            .ok_or(Error::MissingRange)?
            .parse()
            .map_err(Error::Range)?;
        match (status, range) {
            (StatusCode::PARTIAL_CONTENT, ContentRange::Satisfied(segment)) => {
                self.check_segment(segment, length)?;
                Ok(Decision::Append(segment))
            }
            (StatusCode::RANGE_NOT_SATISFIABLE, ContentRange::Unsatisfied { total }) => {
                self.check_total(Some(total))?;
                match self.start.cmp(&total) {
                    std::cmp::Ordering::Less => Err(Error::StillSatisfiable),
                    std::cmp::Ordering::Equal => Ok(Decision::VerifyExisting { total }),
                    std::cmp::Ordering::Greater => Ok(Decision::PastEnd { total }),
                }
            }
            _ => Err(Error::UnexpectedRange),
        }
    }

    fn check_total(self, reported: Option<u64>) -> Result<(), Error> {
        if let Some(expected) = self.expected_total
            && reported != Some(expected)
        {
            return Err(Error::TotalMismatch { expected, reported });
        }
        Ok(())
    }

    fn check_segment(self, segment: Segment, length: Option<u64>) -> Result<(), Error> {
        self.check_total(segment.total)?;
        if segment.offset != self.start {
            return Err(Error::StartMismatch {
                expected: self.start,
                reported: segment.offset,
            });
        }
        let end = match (self.end_inclusive, segment.total) {
            (Some(end), Some(total)) => Some(end.min(total - 1)),
            (None, Some(total)) => Some(total - 1),
            (end, None) => end,
        };
        if let Some(expected) = end
            && expected != segment.end_inclusive()
        {
            return Err(Error::EndMismatch {
                expected,
                reported: segment.end_inclusive(),
            });
        }
        if let Some(reported) = length
            && reported != segment.length()
        {
            return Err(Error::LengthMismatch {
                expected: segment.length(),
                reported,
            });
        }
        Ok(())
    }
}

fn single(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, Error> {
    let mut values = headers.get_all(&name).iter();
    let Some(value) = values.next() else {
        return Ok(None);
    };
    if values.next().is_some() {
        return Err(Error::Repeated(name));
    }
    let text = value.to_str().map_err(|_| Error::Malformed(name))?;
    Ok(Some(text.trim_matches([' ', '\t'])))
}

fn response_length(headers: &HeaderMap) -> Result<Option<u64>, Error> {
    if let Some(value) = single(headers, CONTENT_TYPE)? {
        check_media_type(value)?;
    }
    if single(headers, CONTENT_ENCODING)?.is_some_and(|v| !v.eq_ignore_ascii_case("identity")) {
        return Err(Error::UnsupportedCoding(CONTENT_ENCODING));
    }
    let length = single(headers, CONTENT_LENGTH)?;
    if let Some(transfer) = single(headers, TRANSFER_ENCODING)? {
        if length.is_some() {
            return Err(Error::AmbiguousLength);
        }
        if !transfer.eq_ignore_ascii_case("chunked") {
            return Err(Error::UnsupportedCoding(TRANSFER_ENCODING));
        }
    }
    length
        .map(decimal)
        .transpose()
        .map_err(|_| Error::Malformed(CONTENT_LENGTH))
}

fn token(value: &str) -> bool {
    HeaderName::from_bytes(value.as_bytes()).is_ok()
}

fn check_media_type(value: &str) -> Result<(), Error> {
    let invalid = Error::Malformed(CONTENT_TYPE);
    let (media, mut params) = value.split_at(value.find(';').unwrap_or(value.len()));
    let Some((kind, subtype)) = media.trim_end_matches([' ', '\t']).split_once('/') else {
        return Err(invalid);
    };
    if kind.eq_ignore_ascii_case("multipart") {
        return Err(Error::Multipart);
    }
    if !token(kind) || !token(subtype) {
        return Err(invalid);
    }
    while !params.is_empty() {
        let Some((name, rest)) = params
            .strip_prefix(';')
            .and_then(|p| p.trim_start_matches([' ', '\t']).split_once('='))
        else {
            return Err(invalid);
        };
        if !token(name) {
            return Err(invalid);
        }
        params = if let Some(quoted) = rest.strip_prefix('"') {
            let mut chars = quoted.chars();
            loop {
                match chars.next() {
                    Some('"') => break chars.as_str(),
                    Some('\\') => {
                        chars.next();
                    }
                    None => return Err(invalid),
                    _ => (),
                }
            }
        } else {
            let (param, tail) = rest.split_at(rest.find(';').unwrap_or(rest.len()));
            if !token(param.trim_end_matches([' ', '\t'])) {
                return Err(invalid);
            }
            tail
        }
        .trim_start_matches([' ', '\t']);
    }
    Ok(())
}
