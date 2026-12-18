use crate::headers::Headers;
use crate::redirect::Method;
use http::{HeaderName, HeaderValue};
use url::Url;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidUrl,
    Downgrade,
    InvalidHeaderName,
    InvalidHeaderValue,
}

const HOP: &[&str] = &[
    "connection",
    "keep-alive",
    "proxy-connection",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
    "host",
    "content-length",
    "cookie",
    "cookie2",
];

const CROSS_ORIGIN: &[&str] = &[
    "accept",
    "accept-encoding",
    "accept-language",
    "user-agent",
    "cache-control",
    "pragma",
    "content-type",
    "content-encoding",
    "content-language",
];

fn checked(url: &Url) -> Result<(), Error> {
    let web = matches!(url.scheme(), "http" | "https");
    let host = url.host_str().is_some_and(|host| !host.is_empty());
    if web && host && url.username().is_empty() && url.password().is_none() {
        Ok(())
    } else {
        Err(Error::InvalidUrl)
    }
}

fn origin(url: &Url) -> (&str, Option<url::Host<&str>>, Option<u16>) {
    (url.scheme(), url.host(), url.port_or_known_default())
}

fn entity(name: &str) -> bool {
    name.starts_with("content-") || name == "digest"
}

fn nominated(previous: &Headers) -> Result<Vec<HeaderName>, Error> {
    let mut names = Vec::new();
    for (key, value) in previous.iter() {
        if key.eq_ignore_ascii_case("connection") {
            for token in value.split(',').map(str::trim).filter(|t| !t.is_empty()) {
                names.push(
                    HeaderName::from_bytes(token.as_bytes())
                        .map_err(|_| Error::InvalidHeaderName)?,
                );
            }
        }
    }
    Ok(names)
}

pub fn headers(
    source: &Url,
    target: &Url,
    previous: &Headers,
    old: Method,
    new: Method,
) -> Result<Headers, Error> {
    checked(source)?;
    checked(target)?;
    if source.scheme() == "https" && target.scheme() != "https" {
        return Err(Error::Downgrade);
    }
    let same = origin(source) == origin(target);
    let hop = nominated(previous)?;
    let mut out = Headers::default();
    for (key, value) in previous.iter() {
        let name = HeaderName::from_bytes(key.as_bytes()).map_err(|_| Error::InvalidHeaderName)?;
        HeaderValue::from_str(value).map_err(|_| Error::InvalidHeaderValue)?;
        let lower = name.as_str();
        let dropped = HOP.contains(&lower)
            || hop.contains(&name)
            || (!same && !CROSS_ORIGIN.contains(&lower))
            || (entity(lower) && old != new);
        if !dropped {
            out.put(key, value);
        }
    }
    Ok(out)
}
