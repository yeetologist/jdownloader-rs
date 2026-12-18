use regex::bytes::Regex;
use std::fmt;
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Overflow(String),
    Pattern,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Overflow(digits) => {
                write!(f, "number {digits} does not fit in a signed 64-bit integer")
            }
            Self::Pattern => f.write_str("content range pattern failed to compile"),
        }
    }
}

impl std::error::Error for Error {}

const SPACE: &str = r"[\t\n\x0B\x0C\r ]";

fn patterns() -> Result<&'static [Regex; 5], Error> {
    static CELL: OnceLock<Option<[Regex; 5]>> = OnceLock::new();
    CELL.get_or_init(|| {
        let sources = [
            r"S*([0-9]+)S*-S*([0-9]+)S*/S*(?:\{S*)?([0-9]+|\*)",
            r"S*([0-9]+)S*-S*/S*(?:\{S*)?([0-9]+|\*)",
            r"(?:[\x00-\x7F]|[\xC0-\xFF][\x80-\xBF]*)S*\*S*/S*(?:\{S*)?([0-9]+|\*)",
            r"[ \*]+/S*(?:\{S*)?([0-9]+)",
            r"S*bytesS*-S*([0-9]+)/S*(?:\{S*)?([0-9]+)",
        ];
        let compiled: Result<Vec<Regex>, _> = sources
            .iter()
            .map(|source| Regex::new(&format!("(?is-u){}", source.replace('S', SPACE))))
            .collect();
        compiled.ok().and_then(|list| list.try_into().ok())
    })
    .as_ref()
    .ok_or(Error::Pattern)
}

fn parse(digits: &[u8]) -> Result<i64, Error> {
    let text = String::from_utf8_lossy(digits);
    text.parse().map_err(|_| Error::Overflow(text.into_owned()))
}

fn total(digits: &[u8]) -> Result<i64, Error> {
    if digits == b"*" {
        Ok(-1)
    } else {
        parse(digits)
    }
}

fn group<'a>(captures: &regex::bytes::Captures<'a>, index: usize) -> &'a [u8] {
    captures
        .get(index)
        .map_or(&[][..], |found| found.as_bytes())
}

pub fn range(status: i32, value: Option<&str>) -> Result<Option<[i64; 3]>, Error> {
    let Some(value) = value else {
        return Ok(None);
    };
    let data = value.as_bytes();
    let [full, open, unsatisfied, star, suffix] = patterns()?;
    if let Some(c) = full.captures(data) {
        return Ok(Some([
            parse(group(&c, 1))?,
            parse(group(&c, 2))?,
            total(group(&c, 3))?,
        ]));
    }
    if status != 416
        && let Some(c) = open.captures(data)
    {
        let start = parse(group(&c, 1))?;
        let size = group(&c, 2);
        if size == b"*" {
            return Ok(Some([start, -1, -1]));
        }
        let size = parse(size)?;
        return Ok(Some([start, size.wrapping_sub(1), size]));
    }
    if status == 416
        && let Some(c) = unsatisfied.captures(data)
    {
        return Ok(Some([-1, -1, total(group(&c, 1))?]));
    }
    if status == 206
        && let Some(c) = star.captures(data)
    {
        let size = parse(group(&c, 1))?;
        return Ok(Some([-1, size, size]));
    }
    if let Some(c) = suffix.captures(data) {
        return Ok(Some([0, parse(group(&c, 1))?, parse(group(&c, 2))?]));
    }
    Ok(None)
}

pub fn content_length(value: Option<&str>) -> Result<i64, Error> {
    let Some(text) = value.map(|text| text.trim_matches(|c: char| c <= ' ')) else {
        return Ok(-1);
    };
    if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) {
        parse(text.as_bytes())
    } else {
        Ok(-1)
    }
}

pub fn complete(status: i32, length: Option<&str>, range: Option<&str>) -> Result<i64, Error> {
    match self::range(status, range)? {
        Some(parsed) => Ok(parsed[2]),
        None => content_length(length),
    }
}
