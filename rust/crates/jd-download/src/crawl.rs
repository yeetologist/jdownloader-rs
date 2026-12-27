use crate::hostweb::{
    Fault,
    text::{decode, rx, safe_component},
};
use http::{HeaderMap, HeaderValue, header};
use reqwest::Url;
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

pub const DEFAULT_MAX_ITEMS: usize = 4096;
pub const DEFAULT_MAX_PAGES: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Invalid crawler URL")]
    InvalidUrl,
    #[error("Container not found or offline")]
    NotFound,
    #[error("Container has no downloadable links")]
    Empty,
    #[error("Password required or incorrect")]
    PasswordRequired,
    #[error("CAPTCHA required")]
    CaptchaRequired,
    #[error("Account or login required")]
    AccountRequired,
    #[error("Rate limited ({0:?})")]
    RateLimited(Option<Duration>),
    #[error("Access restricted")]
    Restricted,
    #[error("Unsupported crawler variant")]
    Unsupported,
    #[error("Cancelled")]
    Cancelled,
    #[error("Network request failed")]
    Network,
    #[error("Unexpected crawler response")]
    Protocol,
    #[error("I/O error")]
    Io,
}

impl From<Fault> for Error {
    fn from(value: Fault) -> Self {
        match value {
            Fault::Invalid => Self::Protocol,
            Fault::Cancelled => Self::Cancelled,
            Fault::Request => Self::Network,
            Fault::Delayed(secs) => Self::RateLimited(Some(Duration::from_secs(secs))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub url: Url,
    pub name: Option<String>,
    pub size: Option<u64>,
    pub package: Option<String>,
    pub subdir: Option<String>,
    pub referer: Option<Url>,
    pub password: Option<String>,
}

impl Entry {
    #[must_use]
    pub const fn new(url: Url) -> Self {
        Self {
            url,
            name: None,
            size: None,
            package: None,
            subdir: None,
            referer: None,
            password: None,
        }
    }

    #[must_use]
    pub fn with_name(mut self, name: Option<String>) -> Self {
        self.name = name.and_then(|v| safe_component(&v));
        self
    }

    #[must_use]
    pub const fn with_size(mut self, size: Option<u64>) -> Self {
        self.size = size;
        self
    }

    #[must_use]
    pub fn with_package(mut self, package: Option<String>) -> Self {
        self.package = package.and_then(|v| safe_component(&v));
        self
    }

    #[must_use]
    pub fn with_subdir(mut self, subdir: Option<String>) -> Self {
        self.subdir = subdir.and_then(|v| sanitize_subdir(&v));
        self
    }

    #[must_use]
    pub fn with_referer(mut self, referer: Option<Url>) -> Self {
        self.referer = referer;
        self
    }

    #[must_use]
    pub fn with_password(mut self, password: Option<String>) -> Self {
        self.password = password.filter(|v| !v.is_empty());
        self
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Output {
    pub package: Option<String>,
    pub items: Vec<Entry>,
    pub partial: Option<Error>,
}

impl Output {
    #[must_use]
    pub fn finish(package: Option<String>, items: Vec<Entry>, max_items: usize) -> Self {
        let mut deduped = dedupe_entries(items);
        if deduped.len() > max_items {
            deduped.truncate(max_items);
        }
        Self {
            package: package.and_then(|v| safe_component(&v)),
            items: deduped,
            partial: None,
        }
    }

    #[must_use]
    pub const fn with_partial(mut self, partial: Option<Error>) -> Self {
        self.partial = partial;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    pub password: Option<String>,
    pub max_items: usize,
    pub max_pages: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            password: None,
            max_items: DEFAULT_MAX_ITEMS,
            max_pages: DEFAULT_MAX_PAGES,
        }
    }
}

#[must_use]
pub fn parse_http_url(raw: &str, base: Option<&Url>) -> Option<Url> {
    let trimmed = decode(raw.trim());
    let candidate = trimmed.trim();
    if candidate.is_empty() || candidate.starts_with('#') || candidate.contains('\\') {
        return None;
    }
    let url = match base {
        Some(b) => b.join(candidate).ok()?,
        None => Url::parse(candidate).ok()?,
    };
    if !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    Some(url)
}

#[must_use]
pub fn sanitize_subdir(raw: &str) -> Option<String> {
    let mut parts = Vec::new();
    for segment in raw.split(['/', '\\']) {
        let trimmed = segment.trim();
        if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
            continue;
        }
        if let Some(clean) = safe_component(trimmed) {
            parts.push(clean);
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

#[must_use]
pub fn dedupe_entries(entries: Vec<Entry>) -> Vec<Entry> {
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<Entry> = Vec::new();
    for entry in entries {
        let key = entry.url.as_str().to_owned();
        if let Some(&pos) = index.get(&key) {
            if let Some(existing) = out.get_mut(pos) {
                if existing.name.is_none() {
                    existing.name = entry.name;
                }
                if existing.size.is_none() {
                    existing.size = entry.size;
                }
                if existing.package.is_none() {
                    existing.package = entry.package;
                }
                if existing.subdir.is_none() {
                    existing.subdir = entry.subdir;
                }
                if existing.referer.is_none() {
                    existing.referer = entry.referer;
                }
                if existing.password.is_none() {
                    existing.password = entry.password;
                }
            }
        } else {
            index.insert(key, out.len());
            out.push(entry);
        }
    }
    out
}

#[must_use]
pub fn extract_plaintext_urls(text: &str, base: Option<&Url>) -> Vec<Url> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let re = rx!(r#"https?://[^\s"'<>\]\)]+"#);
    for m in re.find_iter(text) {
        let raw = m
            .as_str()
            .trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}']);
        if let Some(url) = parse_http_url(raw, base)
            && seen.insert(url.as_str().to_owned())
        {
            out.push(url);
        }
    }
    out
}

#[must_use]
pub fn extract_href_urls(html: &str, base: &Url) -> Vec<Url> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let re = rx!(r#"(?:href|src)\s*=\s*(?:"([^"]+)"|'([^']+)'|([^\s"'<>]+))"#);
    for caps in re.captures_iter(html) {
        let Some(raw) = caps
            .get(1)
            .or_else(|| caps.get(2))
            .or_else(|| caps.get(3))
            .map(|m| m.as_str())
        else {
            continue;
        };
        if let Some(url) = parse_http_url(raw, Some(base))
            && seen.insert(url.as_str().to_owned())
        {
            out.push(url);
        }
    }
    out
}

#[must_use]
pub fn referer_headers(referer: &Url) -> HeaderMap {
    let mut headers = HeaderMap::new();
    if let Ok(val) = HeaderValue::from_str(referer.as_str()) {
        headers.insert(header::REFERER, val);
    }
    headers
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plaintext_and_href_extraction_dedupes_and_filters() {
        let base = Url::parse("https://example.test/dir/index.html").ok();
        let text = "see https://alpha.test/a.zip, and https://alpha.test/a.zip! plus javascript:alert(1) and https://beta.test/b.mp4.";
        let urls = extract_plaintext_urls(text, base.as_ref());
        assert_eq!(
            urls.iter().map(Url::as_str).collect::<Vec<_>>(),
            vec!["https://alpha.test/a.zip", "https://beta.test/b.mp4"]
        );
        if let Some(base) = base {
            let html = r#"<a href="/files/one.zip">1</a><a href="two.zip">2</a><a href="mailto:a@b">m</a><a href="/files/one.zip">dup</a>"#;
            let hrefs = extract_href_urls(html, &base);
            assert_eq!(
                hrefs.iter().map(Url::as_str).collect::<Vec<_>>(),
                vec![
                    "https://example.test/files/one.zip",
                    "https://example.test/dir/two.zip",
                ]
            );
        }
    }

    #[test]
    fn dedupe_merges_metadata_and_sanitizes_subdir() {
        assert_eq!(
            sanitize_subdir("/foo/../bar\\baz/."),
            Some("foo/bar/baz".to_owned())
        );
        assert_eq!(sanitize_subdir("..///."), None);
        let Some(u1) = parse_http_url("https://host.test/f/1", None) else {
            return;
        };
        let entries = vec![
            Entry::new(u1.clone()).with_name(Some("a.bin".to_owned())),
            Entry::new(u1)
                .with_size(Some(42))
                .with_subdir(Some("sub/dir".to_owned())),
        ];
        let out = Output::finish(Some("Pack".to_owned()), entries, DEFAULT_MAX_ITEMS);
        assert_eq!(out.package.as_deref(), Some("Pack"));
        assert_eq!(out.items.len(), 1);
        assert_eq!(out.items[0].name.as_deref(), Some("a.bin"));
        assert_eq!(out.items[0].size, Some(42));
        assert_eq!(out.items[0].subdir.as_deref(), Some("sub/dir"));
    }
}
