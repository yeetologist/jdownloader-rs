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

pub const LOOPBACK_VAR: &str = "JD_HOSTS_WAVE8_A_ALLOW_LOOPBACK";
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
        500 if matches!(site, "tookapic.com" | "temp.sh") => Err(Error::NotFound),
        401 => Err(Error::AccountRequired),
        403 | 451 => Err(Error::Restricted),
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
        let info = Info {
            id: link.key.clone(),
            canonical: link.url.to_string(),
            site,
            name: link.fid.clone(),
            size: None,
            resumable: !matches!(
                site,
                "xxxaporn.com" | "palcomix.com" | "xbooru.com" | "temp.sh"
            ),
            max_chunks: match site {
                "volafile.org" | "xxxaporn.com" | "palcomix.com" | "xbooru.com" | "temp.sh" => 1,
                _ => MAX_CHUNKS,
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
            && matches!(
                site,
                "badjojo.com"
                    | "tmz.com"
                    | "xxxaporn.com"
                    | "tubous.com"
                    | "videos.sapo.pt"
                    | "sigmatv.com"
                    | "palcomix.com"
                    | "xbooru.com"
            )
        {
            file.probe_media(api, download)
        } else {
            Ok(file)
        }
    }
    fn probe_media(mut self, api: &dyn Api, download: bool) -> Result<Self, Error> {
        match self.transfer(api, &HeaderMap::new(), true) {
            Ok(r) => {
                self.info.size = r
                    .headers()
                    .get(header::CONTENT_LENGTH)
                    .and_then(|v| v.to_str().ok()?.parse().ok())
                    .filter(|n| *n > 0);
            }
            Err(Error::Protocol | Error::NotFound | Error::Restricted)
                if matches!(self.info.site, "tubous.com" | "sigmatv.com") =>
            {
                if download {
                    return Err(wait(600));
                }
            }
            Err(Error::Protocol | Error::Restricted) => return Err(Error::NotFound),
            Err(e) => return Err(e),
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
    fn transfer(&self, api: &dyn Api, headers: &HeaderMap, probe: bool) -> Result<Response, Error> {
        let mut url = self.media.clone();
        let mut post = self.post.as_ref();
        let mut jar = self.cookies.clone();
        let mut h = HeaderMap::new();
        if self.resumable() {
            for key in [header::RANGE, header::IF_RANGE] {
                if let Some(value) = headers.get(&key) {
                    h.insert(key, value.clone());
                }
            }
        }

        if self.referer.origin() == url.origin() {
            h.insert(header::REFERER, header_value(self.referer.as_str())?);
        }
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
            if r.status().as_u16() == 416 && h.contains_key(header::RANGE) {
                return Ok(r);
            }
            if !probe
                && matches!(r.status().as_u16(), 403 | 404)
                && crate::retry::response_delay(&r).is_none()
            {
                match self.info.site {
                    "temp.sh" => return Err(wait(300)),
                    "volafile.org" | "givemegay.com" | "tubous.com" | "sigmatv.com"
                    | "palcomix.com" | "xbooru.com" => return Err(wait(3600)),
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
            if r.headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.contains("html"))
            {
                pages::errors(&hostweb::read_text(r)?)?;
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
