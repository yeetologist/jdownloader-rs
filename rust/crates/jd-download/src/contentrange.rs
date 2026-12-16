use http::HeaderValue;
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
