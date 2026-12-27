mod links;
mod media;
mod network;
mod pages;
#[cfg(test)]
mod tests;

use crate::{
    hostweb::{
        self, Api, CookieJar, Fault,
        text::{decode, first, rx, safe_component, size},
    },
    probe::Response,
    providers::on_domain,
    transport::Client,
};
use hostweb::Net;
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
pub use links::{ALL_DOMAINS, canonical, is_file, link_id, site_host};
use links::{Link, allowed};
use reqwest::Url;
use serde_json::Value;
use std::{
    io::{self, Read},
    time::Duration,
};

pub const LOOPBACK_VAR: &str = "JD_HOSTS_WAVE9_A_ALLOW_LOOPBACK";
pub const MAX_CHUNKS: usize = crate::providers::DIRECT_MAX_CHUNKS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Invalid host URL")]
    InvalidUrl,
    #[error("File not found")]
    NotFound,
    #[error("Access restricted")]
    Restricted,
    #[error("Captcha required")]
    CaptchaRequired,
    #[error("Account required")]
    AccountRequired,
    #[error("Rate limited ({0:?})")]
    RateLimited(Option<Duration>),
    #[error("Unsupported stream")]
    Unsupported,
    #[error("Cancelled")]
    Cancelled,
    #[error("Network request failed")]
    Network,
    #[error("Unexpected host response")]
    Protocol,
    #[error("I/O error")]
    Io,
}

impl From<Fault> for Error {
    fn from(f: Fault) -> Self {
        match f {
            Fault::Invalid => Self::Protocol,
            Fault::Cancelled => Self::Cancelled,
            Fault::Request => Self::Network,
            Fault::Delayed(s) => wait(s),
        }
    }
}
fn wait(s: u64) -> Error {
    Error::RateLimited(Some(Duration::from_secs(s)))
}
fn validate(site: &str, url: &Url) -> Result<(), Error> {
    if url.scheme() != "https"
        || url.port().is_some()
        || url.password().is_some()
        || !url.username().is_empty()
        || !url.host_str().is_some_and(|h| allowed(site, h))
    {
        return Err(Error::InvalidUrl);
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub id: String,
    pub canonical: String,
    pub site: &'static str,
    pub name: String,
    pub size: Option<u64>,
    pub resumable: bool,
    pub max_chunks: usize,
}
#[derive(Clone)]
pub struct File {
    info: Info,
    media: Url,
    post: Option<String>,
    referer: Url,
    cookies: CookieJar,
    cancel: CancelToken,
}

struct Visit<'a> {
    api: &'a dyn Api,
    cancel: &'a CancelToken,
    link: Link,
    info: Info,
    download: bool,
    post: Option<String>,
    cookies: CookieJar,
}

fn status(r: &Response, site: &str) -> Result<(), Error> {
    if let Some(s) = crate::retry::response_delay(r) {
        return Err(wait(s));
    }
    match r.status().as_u16() {
        200..=399 => Ok(()),
        404 | 410 => Err(Error::NotFound),
        400 if site == "aparat.com" => Err(Error::NotFound),
        503 if site == "bangbros.com" => Err(Error::NotFound),
        500 if links::buzz(site) => Err(Error::RateLimited(None)),
        401 => Err(Error::AccountRequired),
        403 | 451 => Err(Error::Restricted),
        429 if site.starts_with("amazon.") => Err(wait(3600)),
        429 => Err(Error::RateLimited(None)),
        _ => Err(Error::Protocol),
    }
}

impl Visit<'_> {
    fn target(&self, src: &str) -> Result<Option<Url>, Error> {
        if src.trim().is_empty() {
            return Err(Error::Protocol);
        }
        let mut u = self
            .link
            .url
            .join(&decode(src))
            .map_err(|_| Error::Protocol)?;
        if u.scheme() == "http" {
            u.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
        }
        validate(self.link.site, &u)?;
        if rx!(r"\.(m3u8|mpd)$").is_match(u.path()) {
            return Err(Error::Unsupported);
        }
        Ok(Some(u))
    }
}

fn filename(raw: &str) -> Result<String, Error> {
    let name = safe_component(raw).ok_or(Error::Protocol)?;
    let mut name = name.replace(['<', '>', ':', '"', '|', '?', '*'], "_");
    if crate::publish::validate_name(&name) == Err(crate::publish::NameError::Reserved) {
        name.insert(0, '_');
    }
    crate::publish::validate_name(&name).map_err(|_| Error::Protocol)?;
    Ok(name)
}

fn header_value(s: &str) -> Result<HeaderValue, Error> {
    HeaderValue::from_str(s).map_err(|_| Error::Protocol)
}
pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    File::check(url, cancel)
}
impl File {
    pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
        Self::inspect(&Net::new(network::SCOPE)?, url, cancel, false).map(|f| f.info)
    }
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::open(&Net::new(network::SCOPE)?, url, cancel)
    }
    pub(crate) fn open(api: &dyn Api, url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::inspect(api, url, cancel, true)
    }
    fn inspect(
        api: &dyn Api,
        url: &Url,
        cancel: &CancelToken,
        download: bool,
    ) -> Result<Self, Error> {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let link = links::parse(url.as_str())?;
        let site = link.site;
        let subtitle = links::ard(site) && rx!(r"\.(xml|srt|vtt)$").is_match(link.url.path());
        let info = Info {
            id: link.key.clone(),
            canonical: link.url.to_string(),
            site,
            name: link.fid.clone(),
            size: None,
            resumable: !links::booru(site) && site != "anotepad.com" && !subtitle,
            max_chunks: if links::booru(site) || site == "anotepad.com" || subtitle {
                1
            } else if links::ard(site) || site == "adrive.com" {
                10
            } else {
                MAX_CHUNKS
            },
        };
        let mut v = Visit {
            api,
            cancel,
            link,
            info,
            download,
            post: None,
            cookies: CookieJar::default(),
        };
        let target = v.html()?;
        let probe = target.is_some();
        v.info.name = filename(&decode(&v.info.name))?;
        let media = match target {
            Some(u) => u,
            None if !download => v.link.url.clone(),
            None => return Err(Error::Protocol),
        };
        let file = Self {
            info: v.info,
            media,
            post: v.post,
            referer: v.link.url,
            cookies: v.cookies,
            cancel: cancel.clone(),
        };
        if probe
            && (links::booru(site)
                || links::ard(site)
                || matches!(
                    site,
                    "adrive.com"
                        | "burningcamel.com"
                        | "aparat.com"
                        | "bang.com"
                        | "eroticavipclub.com"
                        | "bangbros.com"
                )
                || (!download && links::vr(site)))
        {
            file.probe_media(api)
        } else {
            Ok(file)
        }
    }
    fn probe_media(mut self, api: &dyn Api) -> Result<Self, Error> {
        let r = self.transfer(api, &HeaderMap::new(), true)?;
        if links::ard(self.info.site) && !self.resumable() {
            return Ok(self);
        }
        self.info.size = r
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()?.parse().ok())
            .filter(|n| *n > 0);
        if matches!(
            self.info.site,
            "adrive.com" | "bang.com" | "eroticavipclub.com" | "bangbros.com"
        ) && let Some(name) = r
            .headers()
            .get(header::CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| first(rx!(r#"filename\*?=(?:UTF-8''|")?([^";]+)"#), s))
        {
            self.info.name =
                filename(&percent_encoding::percent_decode_str(name).decode_utf8_lossy())?;
        }
        Ok(self)
    }
    #[must_use]
    pub fn info(&self) -> &Info {
        &self.info
    }
    #[must_use]
    pub fn name(&self) -> &str {
        &self.info.name
    }
    #[must_use]
    pub fn size(&self) -> Option<u64> {
        self.info.size
    }
    #[must_use]
    pub fn resumable(&self) -> bool {
        self.info.resumable
    }
    #[must_use]
    pub fn max_chunks(&self, requested: usize) -> usize {
        requested.clamp(1, self.info.max_chunks)
    }
    #[must_use]
    pub fn id(&self) -> String {
        self.info.id.clone()
    }
    pub fn get(&self, client: &Client, headers: &HeaderMap) -> io::Result<Response> {
        self.fetch(&Net::with_client(client.clone(), network::SCOPE), headers)
    }
    pub(crate) fn fetch(&self, api: &dyn Api, headers: &HeaderMap) -> io::Result<Response> {
        self.download(api, headers).map_err(io::Error::other)
    }
    fn download(&self, api: &dyn Api, headers: &HeaderMap) -> Result<Response, Error> {
        self.transfer(api, headers, false)
    }
    fn transfer_headers(&self, headers: &HeaderMap) -> Result<HeaderMap, Error> {
        let mut h = HeaderMap::new();
        if links::ard(self.info.site) && !self.resumable() {
            h.insert(
                header::ACCEPT_ENCODING,
                HeaderValue::from_static("identity"),
            );
        }
        if self.resumable() {
            for key in [header::RANGE, header::IF_RANGE] {
                if let Some(value) = headers.get(&key) {
                    h.insert(key, value.clone());
                }
            }
        }

        if self.referer.origin() == self.media.origin() {
            h.insert(header::REFERER, header_value(self.referer.as_str())?);
        }
        Ok(h)
    }
    fn transfer(&self, api: &dyn Api, headers: &HeaderMap, probe: bool) -> Result<Response, Error> {
        let mut url = self.media.clone();
        let mut post = self.post.as_ref();
        let mut jar = self.cookies.clone();
        let mut h = self.transfer_headers(headers)?;
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            validate(self.info.site, &url)?;
            if rx!(r"\.(?:m3u8|mpd)$").is_match(url.path()) {
                return Err(Error::Unsupported);
            }
            let cookie = jar.header_for(&url);
            let r = match post {
                Some(body) => api.post(&url, &h, body.clone(), cookie),
                None => api.get(&url, &h, cookie),
            }
            .map_err(|_| Error::Network)?;
            jar.absorb(&url, r.headers());
            if links::ard(self.info.site)
                && (rx!("br-fernsehen-tafel_").is_match(url.as_str())
                    || r.headers()
                        .get(header::ETAG)
                        .is_some_and(|v| v == r#""cc135f46ae35ba958d6f753790a1a76b:1507796934""#))
            {
                return Err(Error::Restricted);
            }
            if r.status().as_u16() == 416 && h.contains_key(header::RANGE) {
                return Ok(r);
            }
            if !probe
                && matches!(r.status().as_u16(), 403 | 404)
                && crate::retry::response_delay(&r).is_none()
            {
                match self.info.site {
                    "blockfilestore.com" => return Err(wait(300)),
                    site if site.starts_with("amazon.") => return Err(wait(3600)),
                    _ => {}
                }
            }
            status(&r, self.info.site)?;
            if let Some(next) = hostweb::redirect(r.status(), r.headers(), &url) {
                let next = next?;
                if !matches!(r.status().as_u16(), 307 | 308) {
                    post = None;
                }
                if post.is_some() && next.origin() != url.origin() {
                    return Err(Error::InvalidUrl);
                }
                if next.origin() != url.origin() {
                    h.remove(header::REFERER);
                }
                url = next;
                continue;
            }
            if self.info.site == "anotepad.com" {
                return pages::note_response(&hostweb::read_text(r)?);
            }
            let html = r
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.to_ascii_lowercase().contains("html"));
            if links::buzz(self.info.site) && (html || r.headers().contains_key("hx-redirect")) {
                let next = network::buzz_redirect(r, &url)?;
                if next.origin() != url.origin() {
                    h.remove(header::REFERER);
                }
                url = next;
                continue;
            }
            if html {
                let body = hostweb::read_text(r)?;
                pages::errors(&body)?;
                if self.info.site == "adrive.com" {
                    let next = network::adrive_next(&body, &url)?;
                    if next.origin() != url.origin() {
                        h.remove(header::REFERER);
                    }
                    url = next;
                    continue;
                }
                return Err(Error::Protocol);
            }
            return checked(r);
        }
        Err(Error::Protocol)
    }
}
fn checked(r: Response) -> Result<Response, Error> {
    let mime = r
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if mime.contains("mpegurl") || mime.contains("dash+xml") {
        return Err(Error::Unsupported);
    }
    if mime.contains("html") || mime.contains("json") || !matches!(r.status().as_u16(), 200 | 206) {
        return Err(Error::Protocol);
    }
    let (parts, mut body) = r.into_parts();
    let mut prefix = Vec::new();
    body.by_ref()
        .take(512)
        .read_to_end(&mut prefix)
        .map_err(|_| Error::Io)?;
    let start = String::from_utf8_lossy(&prefix);
    let start = start.trim_start_matches('\u{feff}');
    if rx!(r"^\s*(?:#EXTM3U|(?:<\?xml[^>]*>\s*)?<MPD\b)").is_match(start) {
        return Err(Error::Unsupported);
    }
    if prefix.is_empty()
        || rx!(r"^\s*(?:<!doctype|<html|<head|<script|<body|<title)").is_match(start)
    {
        return Err(Error::Protocol);
    }
    Ok(http::Response::from_parts(
        parts,
        Box::new(io::Cursor::new(prefix).chain(body)),
    ))
}

pub use check as info;
pub fn open(url: &Url, cancel: &CancelToken) -> Result<File, Error> {
    File::resolve(url, cancel)
}
pub fn open_range(file: &File, headers: &HeaderMap) -> Result<Response, Error> {
    file.download(&Net::new(network::SCOPE)?, headers)
}
pub fn download(url: &Url, cancel: &CancelToken) -> Result<Response, Error> {
    open_range(&open(url, cancel)?, &HeaderMap::new())
}
