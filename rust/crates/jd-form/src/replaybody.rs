use crate::forward;
use crate::headers::Headers;
use crate::redirect::{Method, transition};
use url::Url;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidTransition,
    CrossOriginBody,
    Forward(forward::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidTransition => f.write_str("invalid redirect transition"),
            Self::CrossOriginBody => f.write_str("cross-origin request body forwarding"),
            Self::Forward(error) => write!(f, "redirect headers rejected: {error:?}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<forward::Error> for Error {
    fn from(error: forward::Error) -> Self {
        Self::Forward(error)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    pub method: Method,
    pub headers: Headers,
    pub body: Option<Vec<u8>>,
}

fn origin(url: &Url) -> (&str, Option<url::Host<&str>>, Option<u16>) {
    (url.scheme(), url.host(), url.port_or_known_default())
}

pub fn plan(
    status: u16,
    source: &Url,
    target: &Url,
    previous: &Headers,
    method: Method,
    body: Option<&[u8]>,
) -> Result<Plan, Error> {
    if !matches!(status, 301..=303 | 307 | 308) || (body.is_some() && method != Method::Post) {
        return Err(Error::InvalidTransition);
    }
    let next = transition(status, method).ok_or(Error::InvalidTransition)?;
    let mut headers = forward::headers(source, target, previous, method, next)?;
    for name in ["content-length", "transfer-encoding"] {
        while headers.remove(name).is_some() {}
    }
    let body = match (next, body) {
        (Method::Post, Some(bytes)) => {
            if origin(source) != origin(target) {
                return Err(Error::CrossOriginBody);
            }
            headers.put("Content-Length", &bytes.len().to_string());
            Some(bytes.to_vec())
        }
        _ => None,
    };
    Ok(Plan {
        method: next,
        headers,
        body,
    })
}
