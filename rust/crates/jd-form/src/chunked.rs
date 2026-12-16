use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Malformed,
    Truncated,
    Limit(usize),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed => f.write_str("malformed chunk size"),
            Self::Truncated => f.write_str("truncated chunked body"),
            Self::Limit(max) => write!(f, "decoded body exceeds {max} bytes"),
        }
    }
}

impl std::error::Error for Error {}

struct Cursor<'a> {
    input: &'a [u8],
    position: usize,
}

impl Cursor<'_> {
    fn next(&mut self) -> Option<u8> {
        let byte = self.input.get(self.position).copied();
        if byte.is_some() {
            self.position += 1;
        }
        byte
    }

    fn line(&mut self) -> (Vec<u8>, Option<u8>) {
        let mut text = Vec::new();
        let mut extension = false;
        loop {
            match self.next() {
                Some(byte @ (b'\n' | b'\r')) => return (text, Some(byte)),
                None => return (text, None),
                Some(byte) => {
                    extension |= byte == b';';
                    if !extension {
                        text.push(byte);
                    }
                }
            }
        }
    }

    fn trailers_end(&self) -> bool {
        self.input
            .get(self.position..)
            .is_some_and(|rest| rest.windows(2).any(|pair| pair == b"\r\n"))
    }
}

fn parse_size(text: &[u8]) -> Result<i64, Error> {
    let start = text.iter().position(|&b| b > b' ').unwrap_or(text.len());
    let end = text
        .iter()
        .rposition(|&b| b > b' ')
        .map_or(start, |i| i + 1);
    let trimmed = text.get(start..end).unwrap_or_default();
    let (negative, digits) = match trimmed.split_first() {
        Some((b'-', rest)) => (true, rest),
        Some((b'+', rest)) => (false, rest),
        _ => (false, trimmed),
    };
    if digits.is_empty() {
        return Err(Error::Malformed);
    }
    let mut value: i64 = 0;
    for &byte in digits {
        let digit = char::from(byte).to_digit(16).filter(|_| byte.is_ascii());
        let digit = digit.ok_or(Error::Malformed)?;
        value = value * 16 + i64::from(digit);
        if value > 1 << 31 {
            return Err(Error::Malformed);
        }
    }
    let value = if negative { -value } else { value };
    if i32::try_from(value).is_err() {
        return Err(Error::Malformed);
    }
    Ok(value)
}

pub fn decode(input: &[u8], max_output: usize) -> Result<Vec<u8>, Error> {
    let mut cursor = Cursor { input, position: 0 };
    let mut output = Vec::new();
    let mut previous = false;
    loop {
        if previous && cursor.next() == Some(b'\r') {
            cursor.next();
        }
        let (text, end) = cursor.line();
        if end.is_none() && text.is_empty() {
            return Err(Error::Truncated);
        }
        if end == Some(b'\r') {
            cursor.next();
        }
        let size = if text.is_empty() {
            0
        } else {
            parse_size(&text)?
        };
        if size == 0 {
            return if cursor.trailers_end() {
                Ok(output)
            } else {
                Err(Error::Truncated)
            };
        }
        let size = usize::try_from(size).map_err(|_| Error::Malformed)?;
        let rest = input.get(cursor.position..).unwrap_or_default();
        let available = size.min(rest.len());
        if output.len().saturating_add(available) > max_output {
            return Err(Error::Limit(max_output));
        }
        output.extend_from_slice(rest.get(..available).unwrap_or_default());
        cursor.position += available;
        if available < size {
            return Err(Error::Truncated);
        }
        previous = true;
    }
}
