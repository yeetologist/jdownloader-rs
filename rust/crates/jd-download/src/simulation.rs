use crate::ranges::ByteRange;
use http::{
    HeaderValue, Method, Request, Response,
    header::{IF_RANGE, RANGE},
};
use jd_form::cancel::CancelToken;
use std::{
    collections::VecDeque,
    fmt,
    io::{self, ErrorKind, Read},
};

pub const MAX_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_STEPS: usize = 256;
pub const MAX_FAULTS: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    UnsupportedVersion,
    ZeroWidth,
    InvalidFault,
    TooManyFaults,
    TooManySteps,
    TooManyBytes,
    Method,
    Range,
    IfRange,
    Exhausted,
    Pending(usize),
    Injected(ErrorKind),
    Cancelled,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::UnsupportedVersion => "expected HTTP/1.0 or HTTP/1.1",
            Self::ZeroWidth => "fragment width must be positive",
            Self::InvalidFault => "invalid or unreachable body fault",
            Self::TooManyFaults => "body fault limit exceeded",
            Self::TooManySteps => "script step limit exceeded",
            Self::TooManyBytes => "synthetic data limit exceeded",
            Self::Method => "expected GET",
            Self::Range => "unexpected Range fields",
            Self::IfRange => "unexpected If-Range fields",
            Self::Exhausted => "no more scripted requests",
            Self::Pending(count) => return write!(f, "{count} scripted requests outstanding"),
            Self::Injected(kind) => return write!(f, "scripted failure: {kind}"),
            Self::Cancelled => "scripted cancellation",
        })
    }
}

impl std::error::Error for Error {}

impl From<Error> for io::Error {
    fn from(error: Error) -> Self {
        let kind = match error {
            Error::Exhausted => ErrorKind::UnexpectedEof,
            Error::Injected(kind) => kind,
            Error::Cancelled => ErrorKind::Other,
            _ => ErrorKind::InvalidInput,
        };
        Self::new(kind, error)
    }
}

#[derive(Clone)]
pub enum Fault {
    Interrupt(usize),
    Truncate(usize),
    Fail(usize, ErrorKind),
    Cancel(usize, CancelToken),
}

impl Fault {
    fn offset(&self) -> usize {
        match self {
            Self::Interrupt(n) | Self::Truncate(n) | Self::Fail(n, _) | Self::Cancel(n, _) => *n,
        }
    }
}

pub struct Fragmented {
    bytes: Box<[u8]>,
    position: usize,
    width: usize,
    faults: VecDeque<Fault>,
}

impl Fragmented {
    pub fn new(
        bytes: impl AsRef<[u8]>,
        width: usize,
        faults: impl IntoIterator<Item = Fault>,
    ) -> Result<Self, Error> {
        let bytes = bytes.as_ref();
        if width == 0 {
            return Err(Error::ZeroWidth);
        }
        if bytes.len() > MAX_BYTES {
            return Err(Error::TooManyBytes);
        }
        let mut queue = VecDeque::new();
        let mut minimum = 0;
        for fault in faults {
            if queue.len() == MAX_FAULTS {
                return Err(Error::TooManyFaults);
            }
            let offset = fault.offset();
            if offset < minimum
                || offset > bytes.len()
                || matches!(fault, Fault::Fail(_, ErrorKind::Interrupted))
            {
                return Err(Error::InvalidFault);
            }
            minimum = if matches!(fault, Fault::Interrupt(_)) {
                offset
            } else {
                usize::MAX
            };
            queue.push_back(fault);
        }
        Ok(Self {
            bytes: bytes.into(),
            position: 0,
            width,
            faults: queue,
        })
    }

    fn current(&self) -> Option<&Fault> {
        self.faults.front().filter(|f| f.offset() == self.position)
    }
}

impl Read for Fragmented {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        match self.current() {
            Some(Fault::Interrupt(_)) => {
                self.faults.pop_front();
                return Err(Error::Injected(ErrorKind::Interrupted).into());
            }
            Some(Fault::Truncate(_)) => return Ok(0),
            Some(Fault::Fail(_, kind)) => return Err(Error::Injected(*kind).into()),
            Some(Fault::Cancel(_, token)) => {
                token.cancel();
                return Err(Error::Cancelled.into());
            }
            None => (),
        }
        let end = self.faults.front().map_or(self.bytes.len(), Fault::offset);
        let n = (end - self.position).min(self.width).min(buf.len());
        buf[..n].copy_from_slice(&self.bytes[self.position..self.position + n]);
        self.position += n;
        if let Some(Fault::Cancel(_, token)) = self.current() {
            token.cancel();
        }
        Ok(n)
    }
}

pub enum Expected {
    Full,
    Range(ByteRange, Option<HeaderValue>),
}

impl Expected {
    fn check(&self, request: &Request<()>) -> Result<(), Error> {
        if request.method() != Method::GET {
            return Err(Error::Method);
        }
        let (range, validator) = match self {
            Self::Full => (None, None),
            Self::Range(range, validator) => (Some(range.to_string()), validator.as_ref()),
        };
        let headers = request.headers();
        if !headers
            .get_all(RANGE)
            .iter()
            .map(HeaderValue::as_bytes)
            .eq(range.as_deref().map(str::as_bytes))
        {
            return Err(Error::Range);
        }
        if !headers.get_all(IF_RANGE).iter().eq(validator) {
            return Err(Error::IfRange);
        }
        Ok(())
    }
}

pub struct Step {
    expected: Expected,
    result: Result<Response<Fragmented>, ErrorKind>,
}

impl Step {
    #[must_use]
    pub fn fail(expected: Expected, kind: ErrorKind) -> Self {
        Self {
            expected,
            result: Err(kind),
        }
    }

    #[must_use]
    pub fn reply(expected: Expected, response: Response<Fragmented>) -> Self {
        Self {
            expected,
            result: Ok(response),
        }
    }

    fn charge(&self, budget: &mut usize) -> Result<(), Error> {
        let mut debit = |count| {
            *budget = budget.checked_sub(count).ok_or(Error::TooManyBytes)?;
            Ok::<_, Error>(())
        };
        if let Expected::Range(_, Some(value)) = &self.expected {
            debit(value.len())?;
        }
        if let Ok(response) = &self.result {
            debit(response.body().bytes.len())?;
            for (name, value) in response.headers() {
                debit(name.as_str().len())?;
                debit(value.len())?;
            }
        }
        Ok(())
    }
}

pub struct Script {
    steps: VecDeque<Step>,
}

impl Script {
    pub fn new(steps: impl IntoIterator<Item = Step>) -> Result<Self, Error> {
        let mut queue = VecDeque::new();
        let mut budget = MAX_BYTES;
        for step in steps {
            if queue.len() == MAX_STEPS {
                return Err(Error::TooManySteps);
            }
            step.charge(&mut budget)?;
            queue.push_back(step);
        }
        Ok(Self { steps: queue })
    }

    #[must_use]
    pub fn remaining(&self) -> usize {
        self.steps.len()
    }

    pub fn finish(&self) -> Result<(), Error> {
        match self.remaining() {
            0 => Ok(()),
            count => Err(Error::Pending(count)),
        }
    }

    pub fn fetch(&mut self, request: &Request<()>) -> io::Result<Response<Fragmented>> {
        self.steps
            .front()
            .ok_or(Error::Exhausted)?
            .expected
            .check(request)?;
        let step = self.steps.pop_front().ok_or(Error::Exhausted)?;
        step.result.map_err(|kind| Error::Injected(kind).into())
    }
}

pub fn wire(response: Response<Fragmented>) -> Result<impl io::BufRead, Error> {
    let (parts, body) = response.into_parts();
    let version = match parts.version {
        http::Version::HTTP_10 => "HTTP/1.0",
        http::Version::HTTP_11 => "HTTP/1.1",
        _ => return Err(Error::UnsupportedVersion),
    };
    let reason = parts.status.canonical_reason().unwrap_or("");
    let mut head = format!("{version} {} {reason}\r\n", parts.status.as_str()).into_bytes();
    for (name, value) in &parts.headers {
        for piece in [name.as_str().as_bytes(), b": ", value.as_bytes(), b"\r\n"] {
            if piece.len() > MAX_BYTES - head.len() - 2 {
                return Err(Error::TooManyBytes);
            }
            head.extend_from_slice(piece);
        }
    }
    head.extend_from_slice(b"\r\n");
    Ok(io::Cursor::new(head).chain(io::BufReader::new(body)))
}
