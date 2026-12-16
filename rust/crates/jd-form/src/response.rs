use crate::{length, responseheaders::ResponseHeaders};

pub const INVALID_STATUS: i32 = 999;
pub const UNKNOWN_RESPONSE: &str = "unknown HTTP response";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: i32,
    pub message: Option<String>,
    pub header_block: String,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Empty,
    Status(String),
    ContentLength(String),
    Chunked,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("empty HTTP response"),
            Self::Status(code) => write!(f, "invalid status code {code}"),
            Self::ContentLength(length) => write!(f, "invalid content length {length}"),
            Self::Chunked => f.write_str("chunked responses are not supported"),
        }
    }
}

impl std::error::Error for Error {}

fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

fn trim(bytes: &[u8]) -> &[u8] {
    let start = bytes.iter().position(|&b| b > b' ').unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|&b| b > b' ')
        .map_or(start, |i| i + 1);
    &bytes[start..end]
}

fn space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

fn digits(bytes: &[u8], from: usize) -> usize {
    bytes[from..]
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count()
}

fn skip_space(bytes: &[u8], from: usize) -> usize {
    from + bytes[from..].iter().take_while(|&&b| space(b)).count()
}

fn status_from(line: &[u8], at: usize) -> Option<(usize, usize)> {
    let start = skip_space(line, at);
    let len = digits(line, start);
    (len > 0).then_some((start, start + len))
}

fn http_code(line: &[u8]) -> Option<(usize, usize)> {
    if line.len() < 5 || !line[..5].eq_ignore_ascii_case(b"HTTP/") {
        return None;
    }
    let major = digits(line, 5);
    if major == 0 {
        return None;
    }
    let dot = 5 + major;
    let mut ends = Vec::new();
    if line.get(dot) == Some(&b'.') {
        let minor = digits(line, dot + 1);
        ends.extend((1..=minor).rev().map(|n| dot + 1 + n));
    }
    ends.extend((6..=dot).rev());
    ends.into_iter().find_map(|end| status_from(line, end))
}

fn icy_code(line: &[u8]) -> Option<(usize, usize)> {
    if line.len() < 3 || !line[..3].eq_ignore_ascii_case(b"ICY") {
        return None;
    }
    status_from(line, 3)
}

fn line_end(bytes: &[u8]) -> usize {
    bytes
        .iter()
        .position(|&b| b == b'\n')
        .map_or(bytes.len(), |i| i + 1)
}

fn header_end(bytes: &[u8]) -> usize {
    for p in 2..=bytes.len() {
        let w = &bytes[..p];
        if w[p - 2] == b'\n' && w[p - 1] == b'\n' {
            return p;
        }
        if p >= 4 && w[p - 3..] == *b"\n\r\n" {
            return p;
        }
    }
    bytes.len()
}

const HEX: &[u8; 16] = b"0123456789ABCDEF";

fn decode(bytes: &[u8]) -> String {
    let mut text = String::new();
    for &b in bytes {
        if b <= 127 {
            text.push(char::from(b));
        } else {
            text.push('%');
            text.push(char::from(HEX[usize::from(b >> 4)]));
            text.push(char::from(HEX[usize::from(b & 15)]));
        }
    }
    text
}

fn split_lines(text: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = text
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    if lines.len() > 1 {
        while lines.last() == Some(&"") {
            lines.pop();
        }
    }
    lines
}

fn parse_code(line: &[u8], (start, end): (usize, usize)) -> Result<(i32, Option<String>), Error> {
    let text = latin1(&line[start..end]);
    let status = text.parse().map_err(|_| Error::Status(text))?;
    let rest = skip_space(line, end);
    let message = (rest < line.len()).then(|| latin1(&line[rest..]));
    Ok((status, message))
}

pub(crate) fn parse_head(bytes: &[u8]) -> Result<(Response, &[u8]), Error> {
    if bytes.is_empty() {
        return Err(Error::Empty);
    }
    let first = line_end(bytes);
    let line = trim(&bytes[..first]);
    let code = http_code(line);
    let icy = code.is_none().then(|| icy_code(line)).flatten();
    if let Some((_, end)) = icy {
        let rest = skip_space(line, end);
        if rest < line.len() {
            return Err(Error::Status(latin1(&line[rest..])));
        }
    }
    let Some(code) = code else {
        return Ok((
            Response {
                status: INVALID_STATUS,
                message: Some(UNKNOWN_RESPONSE.to_owned()),
                header_block: String::new(),
                body: Vec::new(),
            },
            bytes,
        ));
    };
    let (status, message) = parse_code(line, code)?;
    let rest = &bytes[first..];
    let split = header_end(rest);
    let text = decode(&rest[..split]);
    let header_block = split_lines(&text).join("\n");
    Ok((
        Response {
            status,
            message,
            header_block,
            body: Vec::new(),
        },
        &rest[split..],
    ))
}

pub fn parse(bytes: &[u8]) -> Result<Response, Error> {
    let (mut response, remaining) = parse_head(bytes)?;
    let headers = ResponseHeaders::parse(&response.header_block);
    let chunked = headers
        .get("Transfer-Encoding")
        .is_some_and(|value| value.to_ascii_lowercase().contains("chunked"));
    if chunked {
        return Err(Error::Chunked);
    }
    let field = headers.get("Content-Length");
    let length = length::content_length(field)
        .map_err(|_| Error::ContentLength(field.unwrap_or_default().to_owned()))?;
    let body = if length >= 0 {
        let limit = usize::try_from(length).unwrap_or(usize::MAX);
        &remaining[..limit.min(remaining.len())]
    } else if response.status == 204 {
        &[]
    } else {
        remaining
    };
    response.body = body.to_vec();
    Ok(response)
}
