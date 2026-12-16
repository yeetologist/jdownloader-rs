use http::header::{ACCEPT_ENCODING, RANGE};
use http::{HeaderMap, HeaderValue, Method};
use std::fmt;
use std::num::NonZeroU64;
use std::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClosedRange {
    first: u64,
    last: u64,
}

impl ClosedRange {
    #[must_use]
    pub fn first(self) -> u64 {
        self.first
    }

    #[must_use]
    pub fn last(self) -> u64 {
        self.last
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByteRange {
    Closed(ClosedRange),
    OpenEnded(u64),
    Suffix(NonZeroU64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeError {
    Syntax,
    Overflow,
    Reversed,
    ZeroSuffix,
}

impl fmt::Display for RangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Syntax => "expected one canonical bytes range",
            Self::Overflow => "byte range number exceeds u64",
            Self::Reversed => "last byte precedes first byte",
            Self::ZeroSuffix => "suffix length must be positive",
        })
    }
}

impl std::error::Error for RangeError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplyError {
    NotGet,
    RangeConflict,
    EncodingConflict,
    InvalidHeader,
    Capacity,
}

impl fmt::Display for ApplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotGet => "a range request requires GET",
            Self::RangeConflict => "Range already present",
            Self::EncodingConflict => "expected a single identity Accept-Encoding",
            Self::InvalidHeader => "range cannot be represented as a header value",
            Self::Capacity => "not enough header slots for range request",
        })
    }
}

impl std::error::Error for ApplyError {}

impl ByteRange {
    pub fn closed(first: u64, last: u64) -> Result<Self, RangeError> {
        if first > last {
            return Err(RangeError::Reversed);
        }
        Ok(Self::Closed(ClosedRange { first, last }))
    }

    pub fn suffix(length: u64) -> Result<Self, RangeError> {
        NonZeroU64::new(length)
            .map(Self::Suffix)
            .ok_or(RangeError::ZeroSuffix)
    }

    pub fn apply(self, method: &Method, headers: &mut HeaderMap) -> Result<(), ApplyError> {
        if method != Method::GET {
            return Err(ApplyError::NotGet);
        }
        if headers.contains_key(RANGE) {
            return Err(ApplyError::RangeConflict);
        }
        let mut encodings = headers.get_all(ACCEPT_ENCODING).iter();
        let needs_identity = match encodings.next() {
            None => true,
            Some(value)
                if value.as_bytes().eq_ignore_ascii_case(b"identity")
                    && encodings.next().is_none() =>
            {
                false
            }
            Some(_) => return Err(ApplyError::EncodingConflict),
        };
        let value =
            HeaderValue::from_str(&self.to_string()).map_err(|_| ApplyError::InvalidHeader)?;
        headers
            .try_insert(RANGE, value)
            .map_err(|_| ApplyError::Capacity)?;
        if needs_identity
            && headers
                .try_insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"))
                .is_err()
        {
            headers.remove(RANGE);
            return Err(ApplyError::Capacity);
        }
        Ok(())
    }
}

impl fmt::Display for ByteRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Closed(range) => write!(f, "bytes={}-{}", range.first, range.last),
            Self::OpenEnded(first) => write!(f, "bytes={first}-"),
            Self::Suffix(length) => write!(f, "bytes=-{length}"),
        }
    }
}

impl FromStr for ByteRange {
    type Err = RangeError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let (first, last) = value
            .strip_prefix("bytes=")
            .and_then(|spec| spec.split_once('-'))
            .ok_or(RangeError::Syntax)?;
        match (first, last) {
            ("", length) => Self::suffix(decimal(length)?),
            (offset, "") => Ok(Self::OpenEnded(decimal(offset)?)),
            _ => Self::closed(decimal(first)?, decimal(last)?),
        }
    }
}

fn decimal(value: &str) -> Result<u64, RangeError> {
    if value.is_empty()
        || (value.len() > 1 && value.starts_with('0'))
        || !value.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(RangeError::Syntax);
    }
    value.parse().map_err(|_| RangeError::Overflow)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanError {
    ZeroSegmentSize,
    PrefixBeyondLength { prefix: u64, length: u64 },
}

impl fmt::Display for PlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroSegmentSize => f.write_str("segment size must be positive"),
            Self::PrefixBeyondLength { prefix, length } => {
                write!(f, "durable prefix {prefix} exceeds file length {length}")
            }
        }
    }
}

impl std::error::Error for PlanError {}

#[derive(Clone, Debug)]
pub struct Segments {
    cursor: u64,
    length: Option<u64>,
    limit: NonZeroU64,
    remaining: u64,
}

impl Segments {
    pub fn new(
        durable_prefix: u64,
        length: Option<u64>,
        segment_size: u64,
    ) -> Result<Self, PlanError> {
        let limit = NonZeroU64::new(segment_size).ok_or(PlanError::ZeroSegmentSize)?;
        let remaining = match length {
            None => 1,
            Some(total) => total
                .checked_sub(durable_prefix)
                .ok_or(PlanError::PrefixBeyondLength {
                    prefix: durable_prefix,
                    length: total,
                })?
                .div_ceil(limit.get()),
        };
        Ok(Self {
            cursor: durable_prefix,
            length,
            limit,
            remaining,
        })
    }

    fn take_at(&mut self, index: u64) -> Option<ByteRange> {
        if index >= self.remaining {
            self.remaining = 0;
            return None;
        }
        self.remaining -= index + 1;
        let Some(length) = self.length else {
            return Some(ByteRange::OpenEnded(self.cursor));
        };
        let first = self.cursor + index * self.limit.get();
        self.cursor = first + self.limit.get().min(length - first);
        Some(ByteRange::Closed(ClosedRange {
            first,
            last: self.cursor - 1,
        }))
    }
}

impl Iterator for Segments {
    type Item = ByteRange;

    fn next(&mut self) -> Option<Self::Item> {
        self.take_at(0)
    }

    fn nth(&mut self, n: usize) -> Option<Self::Item> {
        self.take_at(u64::try_from(n).unwrap_or(u64::MAX))
    }

    fn last(mut self) -> Option<Self::Item> {
        self.take_at(self.remaining.checked_sub(1)?)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let upper = usize::try_from(self.remaining).ok();
        (upper.unwrap_or(usize::MAX), upper)
    }
}

impl std::iter::FusedIterator for Segments {}
