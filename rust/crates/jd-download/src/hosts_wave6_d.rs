mod links;
mod pages;
#[cfg(test)]
mod tests;
mod video;

use crate::{
    hostweb::{
        self, Api, CookieJar, Fault, Net, Scope,
        text::{decode, first, rx, safe_component, size},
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

pub const LOOPBACK_VAR: &str = "JD_HOSTS_WAVE6_D_ALLOW_LOOPBACK";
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
        label: "Wave 6 D",
        loopback_var: LOOPBACK_VAR,
        media: |h| ALL_DOMAINS.iter().any(|s| allowed(s, h)),
        plain_media: false,
    }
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
    referer: Url,
    cookies: CookieJar,
    post: Option<String>,
    inline: Option<Vec<u8>>,
    cancel: CancelToken,
}

struct Visit<'a> {
    api: &'a dyn Api,
    cancel: &'a CancelToken,
    link: Link,
    info: Info,
    download: bool,
    cookies: CookieJar,
    post: Option<String>,
    inline: Option<Vec<u8>>,
}

fn status(r: &Response, site: &str) -> Result<(), Error> {
    if let Some(s) = crate::retry::response_delay(r) {
        return Err(wait(s));
    }
    match r.status().as_u16() {
        200..=399 => Ok(()),
        404 | 410 => Err(Error::NotFound),
        400 if matches!(site, "degoo.com" | "zmags.com") => Err(Error::NotFound),
        403 if site == "bitporno.to" => Err(Error::NotFound),
        429 if site == "researchgate.net" => Err(wait(600)),
        503 if site == "simfileshare.net" => Err(wait(1800)),
        401 => Err(Error::AccountRequired),
        403 | 451 => Err(Error::Restricted),
        429 => Err(Error::RateLimited(None)),
        _ => Err(Error::Protocol),
    }
}

impl Visit<'_> {
    fn response(
        &mut self,
        mut url: Url,
        mut body: Option<String>,
        mut headers: HeaderMap,
    ) -> Result<(Url, Response), Error> {
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            validate(self.link.site, &url)?;
            let cookie = self.cookies.header_for(&url);
            let r = match &body {
                Some(b) => self.api.post(&url, &headers, b.clone(), cookie),
                None => self.api.get(&url, &headers, cookie),
            }
            .map_err(|_| Error::Network)?;
            self.cookies.absorb(&url, r.headers());
            status(&r, self.link.site)?;
            if let Some(next) = hostweb::redirect(r.status(), r.headers(), &url) {
                let next = next?;
                if next.origin() != url.origin() {
                    if headers.contains_key(header::AUTHORIZATION) || body.is_some() {
                        return Err(Error::InvalidUrl);
                    }
                    headers.clear();
                }
                if !matches!(r.status().as_u16(), 307 | 308) {
                    body = None;
                    headers.remove(header::CONTENT_TYPE);
                }
                url = next;
                continue;
            }
            return Ok((url, r));
        }
        Err(Error::Protocol)
    }
    fn request(
        &mut self,
        url: Url,
        body: Option<String>,
        headers: HeaderMap,
    ) -> Result<(Url, String), Error> {
        let (url, r) = self.response(url, body, headers)?;
        let text = hostweb::read_text(r)?;
        restrictions(&text)?;
        Ok((url, text))
    }
    fn page(&mut self, url: Url) -> Result<(Url, String), Error> {
        self.request(url, None, HeaderMap::new())
    }
    fn target(&self, src: &str) -> Result<Option<Url>, Error> {
        if src.trim().is_empty() {
            return Err(Error::Protocol);
        }
        let mut u = self
            .link
            .url
            .join(&decode(src.trim()))
            .map_err(|_| Error::Protocol)?;
        if u.scheme() == "http" {
            u.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
        }
        if rx!(r"\.(m3u8|mpd|f4m)$").is_match(u.path()) {
            return self.blocked(Error::Unsupported);
        }
        validate(self.link.site, &u)?;
        Ok(Some(u))
    }
    fn blocked(&self, e: Error) -> Result<Option<Url>, Error> {
        if self.download { Err(e) } else { Ok(None) }
    }
}

fn header_value(s: &str) -> Result<HeaderValue, Error> {
    HeaderValue::from_str(s).map_err(|_| Error::Protocol)
}
fn parse_json(s: &str) -> Result<Value, Error> {
    serde_json::from_str(s).map_err(|_| Error::Protocol)
}
fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}
fn string(v: &Value) -> Result<&str, Error> {
    v.as_str()
        .filter(|v| !v.trim().is_empty())
        .ok_or(Error::Protocol)
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    File::check(url, cancel)
}
impl File {
    pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
        Self::inspect(&Net::new(scope())?, url, cancel, false).map(|f| f.info)
    }
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::open(&Net::new(scope())?, url, cancel)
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
                "researchgate.net" | "degoo.com" | "zmags.com" | "parteeey.de"
            ),
            max_chunks: if matches!(
                site,
                "researchgate.net"
                    | "degoo.com"
                    | "zmags.com"
                    | "parteeey.de"
                    | "simfileshare.net"
                    | "rosefile.net"
                    | "biguz.net"
                    | "uploadfile.pl"
            ) {
                1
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
            cookies: CookieJar::default(),
            post: None,
            inline: None,
        };
        let target = v.locate()?;
        let probe = target.is_some()
            && !download
            && v.info.size.is_none()
            && matches!(
                site,
                "bitporno.to" | "biguz.net" | "aporntv.com" | "web.de" | "wsj.com"
            );
        let name = decode(&v.info.name).replace(['<', '>', ':', '"', '|', '?', '*'], "_");
        v.info.name = safe_component(&name).ok_or(Error::Protocol)?;
        crate::publish::validate_name(&v.info.name).map_err(|_| Error::Protocol)?;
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
            post: v.post,
            inline: v.inline,
            cancel: cancel.clone(),
        };
        if probe {
            let r = file.download(api, &HeaderMap::new())?;
            file.info.size = r
                .headers()
                .get(header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok()?.parse().ok())
                .or(file.info.size);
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
        if self.cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        if let Some(bytes) = &self.inline {
            return http::Response::builder()
                .header(header::CONTENT_LENGTH, bytes.len())
                .body(Box::new(io::Cursor::new(bytes.clone())) as _)
                .map_err(|_| Error::Protocol);
        }
        let mut url = self.media.clone();
        let mut jar = self.cookies.clone();
        let mut post = self.post.as_ref();
        let mut h = HeaderMap::new();
        if self.resumable() {
            for key in [header::RANGE, header::IF_RANGE] {
                if let Some(value) = headers.get(&key) {
                    h.insert(key, value.clone());
                }
            }
        }
        h.insert(header::REFERER, header_value(self.referer.as_str())?);
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            validate(self.info.site, &url)?;
            if rx!(r"\.(m3u8|mpd|f4m)$").is_match(url.path()) {
                return Err(Error::Unsupported);
            }
            let cookie = jar.header_for(&url);
            let r = match post {
                Some(body) => api.post(&url, &h, body.clone(), cookie),
                None => api.get(&url, &h, cookie),
            }
            .map_err(|_| Error::Network)?;
            jar.absorb(&url, r.headers());
            if r.status().as_u16() == 416 {
                return Ok(r);
            }
            if matches!(r.status().as_u16(), 403 | 404)
                && matches!(
                    self.info.site,
                    "researchgate.net" | "degoo.com" | "ak.sv" | "wsj.com"
                )
            {
                return Err(wait(3600));
            }
            status(&r, self.info.site)?;
            if let Some(next) = hostweb::redirect(r.status(), r.headers(), &url) {
                let next = next?;
                if self.info.site == "datpiff.com" && next.path() == "/pop-mixtape-download.php" {
                    return Err(Error::CaptchaRequired);
                }
                if !matches!(r.status().as_u16(), 307 | 308) {
                    post = None;
                } else if post.is_some() && url.origin() != next.origin() {
                    return Err(Error::InvalidUrl);
                }
                url = next;
                continue;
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
    if !matches!(r.status().as_u16(), 200 | 206) {
        return Err(Error::Protocol);
    }
    let (parts, mut body) = r.into_parts();
    let mut prefix = Vec::new();
    body.by_ref()
        .take(512)
        .read_to_end(&mut prefix)
        .map_err(|_| Error::Io)?;
    let text = String::from_utf8_lossy(&prefix);
    let start = text.trim_start_matches('\u{feff}');
    if rx!(r"^\s*(?:#EXTM3U|(?:<\?xml[^>]*>\s*)?<MPD\b)").is_match(start) {
        return Err(Error::Unsupported);
    }
    if mime.contains("html") || mime.contains("json") {
        restrictions(start)?;
        return Err(Error::Protocol);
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
fn restrictions(text: &str) -> Result<(), Error> {
    if rx!(r"premium[ _-]only|account_required|login required|premium users only").is_match(text)
        || rx!(r"only downloadable for registered users|must be logged in to download")
            .is_match(text)
    {
        return Err(Error::AccountRequired);
    }
    if rx!(r"captcha_required|/cdn-cgi/challenge-platform/|g-recaptcha|h-captcha|cf-turnstile")
        .is_match(text)
        || rx!(r"captchas\.net|verification code is wrong").is_match(text)
    {
        return Err(Error::CaptchaRequired);
    }
    if rx!(r"Your IP address exceeds the number of downloads").is_match(text) {
        return Err(wait(300));
    }
    Ok(())
}
