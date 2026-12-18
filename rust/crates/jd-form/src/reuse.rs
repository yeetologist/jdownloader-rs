use crate::bodymode::{self, Mode};
use crate::redirect::Method;
use crate::responseheaders::ResponseHeaders;
use http::HeaderName;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    Http10,
    Http11,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completion {
    Complete,
    Incomplete,
    Error,
}

fn persistent(version: Version, headers: &ResponseHeaders) -> bool {
    let connection = headers.all("Connection");
    (version == Version::Http11 || !connection.is_empty())
        && connection
            .iter()
            .flat_map(|value| value.split(','))
            .all(|token| {
                token
                    .trim_matches([' ', '\t'])
                    .eq_ignore_ascii_case("keep-alive")
            })
        && headers.get("Upgrade").is_none()
        && headers.get("Proxy-Connection").is_none()
}

fn framing(
    version: Version,
    method: Method,
    status: i32,
    headers: &ResponseHeaders,
) -> Option<Mode> {
    let length = match headers.all("Content-Length") {
        [] => None,
        [value] if value.bytes().all(|b| b.is_ascii_digit()) => Some(value.parse().ok()?),
        _ => return None,
    };
    let chunked = match headers.all("Transfer-Encoding") {
        [] => false,
        [value]
            if version == Version::Http11
                && length.is_none()
                && value.eq_ignore_ascii_case("chunked") =>
        {
            true
        }
        _ => return None,
    };
    match status {
        204 if length.is_some() || chunked => None,
        205 if length != Some(0) => None,
        304 => Some(Mode::Empty),
        _ => Some(bodymode::mode(method, status, length, chunked)),
    }
}

#[must_use]
pub fn eligible(
    version: Version,
    method: Method,
    status: i32,
    mode: Mode,
    completion: Completion,
    headers: &ResponseHeaders,
    request_close: bool,
) -> bool {
    !request_close
        && completion == Completion::Complete
        && (200..=599).contains(&status)
        && mode != Mode::UntilEof
        && headers.entries().iter().all(|(name, values)| {
            name.as_ref()
                .is_some_and(|name| HeaderName::from_bytes(name.as_bytes()).is_ok())
                && values
                    .iter()
                    .all(|value| value.bytes().all(|b| b == b'\t' || (b >= b' ' && b != 127)))
        })
        && persistent(version, headers)
        && framing(version, method, status, headers) == Some(mode)
}
