use http::{HeaderMap, StatusCode, header::RETRY_AFTER};
use std::{
    io::ErrorKind,
    time::{Duration, SystemTime},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Transport {
    Io(ErrorKind),
    TemporaryDns,
    Tls,
    Protocol,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Local {
    Io(ErrorKind),
    Integrity,
    Checkpoint,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RetryAfter {
    Absent,
    Invalid,
    Overflow,
    Delay(Duration),
}

impl RetryAfter {
    #[must_use]
    pub fn parse(headers: &HeaderMap, received: SystemTime) -> Self {
        let mut values = headers.get_all(RETRY_AFTER).iter();
        let Some(value) = values.next() else {
            return Self::Absent;
        };
        if values.next().is_some() {
            return Self::Invalid;
        }
        let Ok(raw) = value.to_str() else {
            return Self::Invalid;
        };
        let text = raw.trim_matches([' ', '\t']);
        if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) {
            return text.parse().map_or(Self::Overflow, |secs| {
                Self::Delay(Duration::from_secs(secs))
            });
        }
        httpdate::parse_http_date(text).map_or(Self::Invalid, |date| {
            Self::Delay(date.duration_since(received).unwrap_or_default())
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Transport(Transport),
    Http {
        status: StatusCode,
        retry_after: RetryAfter,
    },
    Local(Local),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Disposition {
    Retryable,
    Terminal,
}

impl Failure {
    #[must_use]
    pub fn http(status: StatusCode, headers: &HeaderMap, received: SystemTime) -> Self {
        Self::Http {
            status,
            retry_after: RetryAfter::parse(headers, received),
        }
    }

    #[must_use]
    pub fn disposition(self) -> Disposition {
        let transient = match self {
            Self::Http { status, .. } => {
                matches!(status.as_u16(), 408 | 425 | 429 | 500 | 502 | 503 | 504)
            }
            Self::Transport(
                Transport::TemporaryDns
                | Transport::Io(
                    ErrorKind::UnexpectedEof
                    | ErrorKind::ConnectionReset
                    | ErrorKind::ConnectionAborted
                    | ErrorKind::ConnectionRefused
                    | ErrorKind::BrokenPipe
                    | ErrorKind::NetworkUnreachable
                    | ErrorKind::HostUnreachable
                    | ErrorKind::NetworkDown,
                ),
            ) => true,
            Self::Transport(Transport::Io(kind)) | Self::Local(Local::Io(kind)) => matches!(
                kind,
                ErrorKind::TimedOut | ErrorKind::Interrupted | ErrorKind::WouldBlock
            ),
            Self::Local(_) | Self::Transport(_) => false,
        };
        if transient {
            Disposition::Retryable
        } else {
            Disposition::Terminal
        }
    }
}
