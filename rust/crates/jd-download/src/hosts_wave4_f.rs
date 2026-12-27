mod files;
mod links;
mod network;
mod pages;
#[cfg(test)]
mod tests;

use crate::{
    hostweb::{
        self, Api, CookieJar, Fault, Net, Scope,
        text::{decode, first, rx, safe_component, size, url_name},
    },
    probe::Response,
    providers::on_domain,
    transport::Client,
};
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

pub const LOOPBACK_VAR: &str = "JD_HOSTS_WAVE4_F_ALLOW_LOOPBACK";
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
fn scope() -> Scope {
    Scope {
        label: "Wave 4 F",
        loopback_var: LOOPBACK_VAR,
        media: |h| ALL_DOMAINS.iter().any(|s| allowed(s, h)),
        plain_media: true,
    }
}
fn validate(site: &str, url: &Url) -> Result<(), Error> {
    if !matches!(url.scheme(), "http" | "https")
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

fn status(r: &Response, site: &str, media: bool) -> Result<(), Error> {
    if let Some(s) = crate::retry::response_delay(r) {
        return Err(wait(s));
    }
    match r.status().as_u16() {
        200..=399 => Ok(()),
        403 | 404 if media && matches!(site, "focus.de" | "doublej.net.au" | "uupload.ir") => {
            Err(wait(3600))
        }
        400 if site == "onlinetvrecorder.com" => Err(Error::NotFound),
        404 | 410 => Err(Error::NotFound),
        401 => Err(Error::AccountRequired),
        403 | 451 => Err(Error::Restricted),
        429 => Err(Error::RateLimited(None)),
        _ => Err(Error::Protocol),
    }
}
struct Session<'a> {
    api: &'a dyn Api,
    cancel: &'a CancelToken,
    site: &'static str,
    jar: &'a mut CookieJar,
}
impl Session<'_> {
    fn send(
        &mut self,
        mut url: Url,
        mut post: Option<String>,
        mut headers: HeaderMap,
        media: bool,
    ) -> Result<(Url, Response), Error> {
        for _ in 0..=10 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            validate(self.site, &url)?;
            if self.site == "77file.com" && url.path() == "/s/" {
                return Err(Error::NotFound);
            }
            let cookie = self.jar.header_for(&url);
            let r = match &post {
                Some(b) => self.api.post(&url, &headers, b.clone(), cookie),
                None => self.api.get(&url, &headers, cookie),
            }
            .map_err(|_| Error::Network)?;
            self.jar.absorb(&url, r.headers());
            if media && r.status().as_u16() == 416 {
                return Ok((url, r));
            }
            status(&r, self.site, media)?;
            let Some(next) = hostweb::redirect(r.status(), r.headers(), &url) else {
                return Ok((url, r));
            };
            let next = next?;
            if !matches!(r.status().as_u16(), 307 | 308) {
                post = None;
            }
            if next.origin() != url.origin() {
                if post.is_some() || next.scheme() == "http" && url.scheme() == "https" {
                    return Err(Error::InvalidUrl);
                }
                headers.retain(|name, _| matches!(*name, header::RANGE | header::IF_RANGE));
            }
            url = next;
        }
        Err(Error::Protocol)
    }
}

fn header_value(s: &str) -> Result<HeaderValue, Error> {
    HeaderValue::from_str(s).map_err(|_| Error::Protocol)
}
fn parse_json(s: &str) -> Result<Value, Error> {
    serde_json::from_str(s).map_err(|_| Error::Protocol)
}
fn string(v: &Value) -> Result<&str, Error> {
    v.as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or(Error::Protocol)
}
fn join(base: &Url, path: &str) -> Result<Url, Error> {
    base.join(&decode(path)).map_err(|_| Error::Protocol)
}
fn xhr() -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    h
}

impl Visit<'_> {
    fn session(&mut self) -> Session<'_> {
        Session {
            api: self.api,
            cancel: self.cancel,
            site: self.link.site,
            jar: &mut self.cookies,
        }
    }
    fn request(
        &mut self,
        url: Url,
        post: Option<String>,
        headers: HeaderMap,
    ) -> Result<(Url, String), Error> {
        let (url, r) = self.session().send(url, post, headers, false)?;
        let body = hostweb::read_text(r)?;
        if rx!(r"cf-turnstile-response|/cdn-cgi/challenge-platform/|captcha_required")
            .is_match(&body)
        {
            return Err(Error::CaptchaRequired);
        }
        if rx!(r"premium (?:users? )?only|account required|login required").is_match(&body) {
            return Err(Error::AccountRequired);
        }
        Ok((url, body))
    }
    fn page(&mut self, url: Url) -> Result<(Url, String), Error> {
        self.request(url, None, HeaderMap::new())
    }
    fn target(&self, src: &str) -> Result<Option<Url>, Error> {
        if src.trim().is_empty() {
            return Err(Error::Protocol);
        }
        if rx!(r"^rtmp|\.(?:m3u8|mpd)(?:[?#]|$)").is_match(src) {
            return Err(Error::Unsupported);
        }
        let url = join(&self.link.url, &src.replace("\\/", "/"))?;
        validate(self.link.site, &url)?;
        Ok(Some(url))
    }
    fn blocked(&self, e: Error) -> Result<Option<Url>, Error> {
        if self.download { Err(e) } else { Ok(None) }
    }
}
pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    File::check(url, cancel)
}
impl File {
    pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
        Self::inspect(
            &network::Pages(Net::new(scope())?),
            url,
            cancel,
            false,
            files::berlin_seconds(),
        )
        .map(|f| f.info)
    }
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::open(&network::Pages(Net::new(scope())?), url, cancel)
    }
    pub(crate) fn open(api: &dyn Api, url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::inspect(api, url, cancel, true, files::berlin_seconds())
    }
    fn inspect(
        api: &dyn Api,
        url: &Url,
        cancel: &CancelToken,
        download: bool,
        seconds: u32,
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
            resumable: !matches!(site, "huaban.com" | "xup.in"),
            max_chunks: match site {
                "onlinetvrecorder.com" => 2,
                "huaban.com" | "doublej.net.au" | "77file.com" | "oracle.com" | "xup.in"
                | "player.bfi.org.uk" => 1,
                _ => MAX_CHUNKS,
            },
        };
        let mut v = Visit {
            api,
            cancel,
            link,
            info,
            download,
            cookies: CookieJar::default(),
            post: None,
        };
        let target = match site {
            "oracle.com" => {
                v.info.name = url_name(&v.link.fid).ok_or(Error::Protocol)?;
                v.blocked(Error::AccountRequired)
            }
            "rtve.es" => v.rtve(),
            "onlinetvrecorder.com" => v.recorder(seconds),
            "my.mail.ru" => v.mail(),
            _ => v.html(),
        }?;
        v.info.name = safe_component(&decode(&v.info.name)).ok_or(Error::Protocol)?;
        let probe = !download
            && target.is_some()
            && v.info.size.is_none()
            && matches!(site, "focus.de" | "my.mail.ru" | "dj1234.com");
        let media = match target {
            Some(u) => u,
            None if !download => v.link.url.clone(),
            None => return Err(Error::Protocol),
        };
        let mut file = Self {
            info: v.info,
            media,
            referer: v.link.url,
            cookies: v.cookies,
            cancel: cancel.clone(),
            post: v.post,
        };
        if probe {
            let r = file.download(api, &HeaderMap::new())?;
            file.info.size = r
                .headers()
                .get(header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok()?.parse().ok());
        }
        Ok(file)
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
        self.fetch(&Net::with_client(client.clone(), scope()), headers)
    }
    pub(crate) fn fetch(&self, api: &dyn Api, headers: &HeaderMap) -> io::Result<Response> {
        self.download(api, headers).map_err(io::Error::other)
    }
    fn download(&self, api: &dyn Api, headers: &HeaderMap) -> Result<Response, Error> {
        let mut jar = self.cookies.clone();
        let mut h = HeaderMap::new();
        if self.resumable() {
            for key in [header::RANGE, header::IF_RANGE] {
                if let Some(value) = headers.get(&key) {
                    h.insert(key, value.clone());
                }
            }
        }
        if self.info.site == "focus.de" {
            h.insert(
                header::REFERER,
                HeaderValue::from_static("https://videoplayer.focus.de/"),
            );
            h.entry(header::RANGE)
                .or_insert(HeaderValue::from_static("bytes=0-"));
        } else {
            h.insert(header::REFERER, header_value(self.referer.as_str())?);
        }
        let (_, r) = Session {
            api,
            cancel: &self.cancel,
            site: self.info.site,
            jar: &mut jar,
        }
        .send(self.media.clone(), self.post.clone(), h, true)?;
        if r.status().as_u16() == 416 {
            return Ok(r);
        }
        checked(r)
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
    if rx!(r"^\s*(?:#EXTM3U|(?:<\?xml[^>]*>\s*)?<MPD\b)").is_match(&start) {
        return Err(Error::Unsupported);
    }
    if prefix.is_empty()
        || rx!(r"^\s*(?:<!doctype|<html|<head|<script|<body|<title)").is_match(&start)
    {
        return Err(Error::Protocol);
    }
    Ok(http::Response::from_parts(
        parts,
        Box::new(io::Cursor::new(prefix).chain(body)),
    ))
}
