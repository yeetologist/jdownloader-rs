mod file;
mod net;
mod page;
#[cfg(test)]
mod tests;

pub use file::{File, Info, check};

use percent_encoding::percent_decode_str;
use reqwest::Url;
use std::time::Duration;

pub const HOST: &str = "rapidgator.net";
pub const DOMAINS: [&str; 3] = ["rapidgator.net", "rapidgator.asia", "rg.to"];
pub const MAX_CHUNKS: usize = 1;
pub const MAX_SIMULTANEOUS: usize = 1;
pub const LOOPBACK_VAR: &str = "JD_RAPIDGATOR_LOOPBACK_PORT";
const MAX_NUMERIC_ID_LEN: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("rapidgator request failed")]
    Request,
    #[error("invalid rapidgator URL")]
    Invalid,
    #[error("unsupported rapidgator link")]
    Unsupported,
    #[error("rapidgator file not found or removed")]
    Missing,
    #[error("rapidgator file requires a password")]
    Password,
    #[error("rapidgator requires a browser CAPTCHA")]
    Captcha,
    #[error("rapidgator file requires an account or publisher subscription")]
    AccountRequired,
    #[error("rapidgator file requires a premium account")]
    PremiumOnly,
    #[error("rapidgator rate or quota limit reached (wait {0}s)")]
    RateLimited(u64),
    #[error("rapidgator file temporarily unavailable (wait {0}s)")]
    Unavailable(u64),
    #[error("rapidgator server rejected range request")]
    RangeRejected,
    #[error("rapidgator operation cancelled")]
    Cancelled,
    #[error("rapidgator page response did not contain a downloadable file")]
    Page,
    #[error("rapidgator server rejected the download")]
    Fatal,
}

impl Error {
    #[must_use]
    pub const fn wait(self) -> Option<Duration> {
        match self {
            Self::RateLimited(secs) | Self::Unavailable(secs) => Some(Duration::from_secs(secs)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    pub id: String,
    pub filename: Option<String>,
    raw_segment: Option<String>,
}

#[must_use]
pub fn known_host(host: &str) -> bool {
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    let stripped = lower.strip_prefix("www.").unwrap_or(&lower);
    DOMAINS.contains(&stripped)
}

#[must_use]
pub fn media_host(host: &str) -> bool {
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    DOMAINS.iter().any(|domain| {
        lower == *domain
            || lower
                .strip_suffix(domain)
                .is_some_and(|prefix| prefix.len() > 1 && prefix.ends_with('.'))
    })
}

fn origin_ok(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.host_str().is_some_and(known_host)
}

fn valid_id(segment: &str) -> bool {
    if segment.is_empty() {
        return false;
    }
    if segment.len() == 32 && segment.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return true;
    }
    segment.len() <= MAX_NUMERIC_ID_LEN && segment.bytes().all(|b| b.is_ascii_digit())
}

fn valid_html_segment(segment: &str) -> bool {
    segment.len() > 5
        && segment
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("html"))
        && !segment.contains('/')
        && !segment.contains('<')
        && !segment.contains('>')
}

pub(crate) fn safe_name(name: &str) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
        || trimmed.bytes().any(|b| b < 0x20 || b == 0x7f)
    {
        return None;
    }
    Some(trimmed.to_owned())
}

fn decode_url_filename(segment: &str) -> Option<String> {
    let without_ext = &segment[..segment.len().checked_sub(5)?];
    let decoded = percent_decode_str(without_ext).decode_utf8().ok()?;
    safe_name(&decoded)
}

#[must_use]
pub fn parse(url: &Url) -> Option<Parsed> {
    if !origin_ok(url) {
        return None;
    }
    let mut parts = url.path_segments()?;
    let prefix = parts.next()?;
    if !prefix.eq_ignore_ascii_case("file") {
        return None;
    }
    let id = parts.next()?;
    if !valid_id(id) {
        return None;
    }
    let rest: Vec<&str> = parts.collect();
    match rest.as_slice() {
        [] | [""] => Some(Parsed {
            id: id.to_owned(),
            filename: None,
            raw_segment: None,
        }),
        [name] if valid_html_segment(name) => Some(Parsed {
            id: id.to_owned(),
            filename: decode_url_filename(name),
            raw_segment: Some((*name).to_owned()),
        }),
        _ => None,
    }
}

#[must_use]
pub fn is_file(url: &Url) -> bool {
    parse(url).is_some()
}

#[must_use]
pub fn is_container(_url: &Url) -> bool {
    false
}

#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    parse(url).map(|parsed| format!("{HOST}://{}", parsed.id))
}

#[must_use]
pub fn content_url(url: &Url) -> Option<Url> {
    let parsed = parse(url)?;
    Url::parse(&format!("https://{HOST}/file/{}", parsed.id)).ok()
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    let parsed = parse(url)?;
    let mut out = Url::parse(&format!("https://{HOST}/")).ok()?;
    match parsed.raw_segment {
        Some(segment) => out.set_path(&format!("/file/{}/{segment}", parsed.id)),
        None => out.set_path(&format!("/file/{}", parsed.id)),
    }
    Some(out)
}

#[must_use]
pub fn url_filename(url: &Url) -> Option<String> {
    parse(url).and_then(|parsed| parsed.filename)
}
