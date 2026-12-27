mod files;
mod links;
mod network;
mod pandora;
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

pub const LOOPBACK_VAR: &str = "JD_HOSTS_WAVE8_D_ALLOW_LOOPBACK";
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
        label: "Wave 8 D",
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
    cancel: CancelToken,
}

struct Visit<'a> {
    api: &'a dyn Api,
    cancel: &'a CancelToken,
    link: Link,
    info: Info,
    download: bool,
    cookies: CookieJar,
}

fn status(r: &Response, site: &str) -> Result<(), Error> {
    if let Some(s) = crate::retry::response_delay(r) {
        return Err(wait(s));
    }
    match r.status().as_u16() {
        200..=399 => Ok(()),
        404 | 410 => Err(Error::NotFound),
        500 if matches!(site, "boxca.com" | "anonym.ninja") => Err(Error::NotFound),
        409 if site == "rghost.net" => Err(Error::NotFound),
        503 if site == "rghost.net" => Err(Error::RateLimited(None)),
        401 if site == "videopress.com" => Err(Error::Restricted),
        401 => Err(Error::AccountRequired),
        403 | 451 => Err(Error::Restricted),
        429 => Err(Error::RateLimited(None)),
        _ => Err(Error::Protocol),
    }
}

impl Visit<'_> {
    fn request(
        &mut self,
        mut url: Url,
        mut body: Option<String>,
        mut headers: HeaderMap,
    ) -> Result<(Url, String), Error> {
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
                if matches!(self.link.site, "luxuretv.com" | "homemoviestube.com")
                    && !next
                        .host_str()
                        .is_some_and(|h| on_domain(h, self.link.site))
                {
                    return Err(Error::NotFound);
                }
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
            let text = hostweb::read_text(r)?;
            return Ok((url, text));
        }
        Err(Error::Protocol)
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
    fn endpoint(&self, path: &str) -> Result<Url, Error> {
        self.link.url.join(path).map_err(|_| Error::Protocol)
    }
    fn named(&mut self, title: &str, ext: &str) {
        let title = title.trim();
        self.info.name = if title.to_ascii_lowercase().ends_with(ext) {
            title.to_owned()
        } else {
            format!("{title}{ext}")
        };
    }
    fn blocked(&self, e: Error) -> Result<Option<Url>, Error> {
        if self.download { Err(e) } else { Ok(None) }
    }
}

fn header_value(s: &str) -> Result<HeaderValue, Error> {
    HeaderValue::from_str(s).map_err(|_| Error::Protocol)
}
fn length(r: &Response) -> Option<u64> {
    r.headers()
        .get(header::CONTENT_LENGTH)?
        .to_str()
        .ok()?
        .parse()
        .ok()
}
fn json(s: &str) -> Result<Value, Error> {
    serde_json::from_str(s).map_err(|_| Error::Protocol)
}
pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    File::check(url, cancel)
}
impl File {
    pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
        Self::inspect(&Net::new(scope())?, url, cancel, false).map(|f| f.info)
    }
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::open(&network::Pages(Net::new(scope())?), url, cancel)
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
                "filesonic.me"
                    | "anonym.ninja"
                    | "homemoviestube.com"
                    | "ironfiles.net"
                    | "vipissy.com"
            ),
            max_chunks: if links::rtl(site)
                || matches!(
                    site,
                    "filesonic.me"
                        | "anonym.ninja"
                        | "homemoviestube.com"
                        | "ironfiles.net"
                        | "vipissy.com"
                        | "pandora.tv"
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
        };
        let target = v.resolve()?;
        v.info.name = safe_component(&decode(&v.info.name)).ok_or(Error::Protocol)?;
        let has_target = target.is_some();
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
        };
        if has_target
            && (site == "video.google.com"
                || !download
                    && (links::rtl(site)
                        || matches!(
                            site,
                            "videopress.com"
                                | "youramateurporn.com"
                                | "jizzbunker.com"
                                | "vivud.com"
                                | "luxuretv.com"
                                | "homemoviestube.com"
                        )))
        {
            let r = match file.download(api, &HeaderMap::new()) {
                Err(Error::Protocol | Error::RateLimited(Some(_)))
                    if matches!(site, "vivud.com" | "jizzbunker.com") =>
                {
                    return Ok(file);
                }
                Err(Error::Protocol | Error::RateLimited(Some(_))) if links::rtl(site) => {
                    return Err(Error::NotFound);
                }
                other => other?,
            };
            file.info.size = length(&r).or(file.info.size);
            if site == "video.google.com" {
                file.google_name(&r)?;
            }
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
        let mut url = self.media.clone();
        let mut jar = self.cookies.clone();
        let mut h = HeaderMap::new();
        if self.resumable() {
            for key in [header::RANGE, header::IF_RANGE] {
                if let Some(value) = headers.get(&key) {
                    h.insert(key, value.clone());
                }
            }
        }

        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            validate(self.info.site, &url)?;
            let referer = if self.referer.origin() == url.origin() {
                self.referer.as_str()
            } else {
                &self.referer[..url::Position::BeforePath]
            };
            h.insert(header::REFERER, header_value(referer)?);
            if rx!(r"\.(?:m3u8|mpd)$").is_match(url.path()) {
                return Err(Error::Unsupported);
            }
            let r = api
                .get(&url, &h, jar.header_for(&url))
                .map_err(|_| Error::Network)?;
            jar.absorb(&url, r.headers());
            if r.status().as_u16() == 416 {
                return Ok(r);
            }
            let site = self.info.site;
            if let Some(seconds) = crate::retry::response_delay(&r) {
                return Err(wait(seconds));
            }
            if matches!(r.status().as_u16(), 403 | 404)
                || (site == "boxca.com" && r.status().as_u16() == 500)
            {
                return Err(match site {
                    "filesonic.me" | "anonym.ninja" | "boxca.com" => wait(300),
                    "video.google.com" => Error::NotFound,
                    "rghost.net" => Error::RateLimited(None),
                    _ => wait(3600),
                });
            }
            status(&r, self.info.site)?;
            if let Some(next) = hostweb::redirect(r.status(), r.headers(), &url) {
                let next = next?;
                validate(self.info.site, &next)?;
                url = next;
                continue;
            }
            let mime = r
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if mime.contains("html") {
                return Err(files::media_error(site, &hostweb::read_text(r)?));
            }
            if site == "video.google.com"
                && !mime.starts_with("video/")
                && !mime.starts_with("image/")
                && !mime.contains("mpegurl")
                && !mime.contains("dash+xml")
            {
                return Err(Error::NotFound);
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

pub fn info(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    check(url, cancel)
}
pub fn open(url: &Url, cancel: &CancelToken) -> Result<File, Error> {
    File::resolve(url, cancel)
}
pub fn download(file: &File) -> Result<Response, Error> {
    file.download(&Net::new(scope())?, &HeaderMap::new())
}
pub fn open_range(file: &File, start: u64, end: Option<u64>) -> Result<Response, Error> {
    if end.is_some_and(|e| e < start) {
        return Err(Error::Protocol);
    }
    let mut h = HeaderMap::new();
    h.insert(
        header::RANGE,
        header_value(&format!(
            "bytes={start}-{}",
            end.map(|n| n.to_string()).unwrap_or_default()
        ))?,
    );
    file.download(&Net::new(scope())?, &h)
}
fn number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}
