mod forms;
mod links;
mod pages;
#[cfg(test)]
mod tests;
use crate::{
    hostweb::{
        self, Api, CookieJar, Fault, Method, Net, Page, Scope, Session,
        text::{decode, first, rx, safe_component, size},
    },
    probe::Response,
    providers::on_domain,
    transport::Client,
};
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use links::Link;
pub use links::{ALL_DOMAINS, canonical, is_file, link_id, site_host};
use reqwest::Url;
use serde_json::Value;
use std::{
    io::{self, Read},
    time::Duration,
};

pub const LOOPBACK_VAR: &str = "JD_HOSTS_WAVE4_D_ALLOW_LOOPBACK";
pub const MAX_CHUNKS: usize = crate::providers::DIRECT_MAX_CHUNKS;
type Web<'a> = Session<'a, dyn Api + 'a>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Invalid URL")]
    InvalidUrl,
    #[error("File not found")]
    NotFound,
    #[error("Access restricted")]
    Restricted,
    #[error("Browser verification required")]
    CaptchaRequired,
    #[error("Account required")]
    AccountRequired,
    #[error("Rate limited ({0:?})")]
    RateLimited(Option<Duration>),
    #[error("Unsupported download method")]
    Unsupported,
    #[error("Cancelled")]
    Cancelled,
    #[error("Network request failed")]
    Network,
    #[error("Invalid host response")]
    Protocol,
    #[error("I/O failure")]
    Io,
}
impl From<Fault> for Error {
    fn from(e: Fault) -> Self {
        match e {
            Fault::Invalid => Self::InvalidUrl,
            Fault::Request => Self::Network,
            Fault::Cancelled => Self::Cancelled,
            Fault::Delayed(s) => delay(s),
        }
    }
}
fn delay(s: u64) -> Error {
    Error::RateLimited(Some(Duration::from_secs(s)))
}

#[derive(Clone, Debug, PartialEq, Eq)]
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
#[derive(Default)]
struct Item {
    name: String,
    size: Option<u64>,
    media: Option<Url>,
    post: Option<String>,
}
impl Item {
    fn direct(&mut self, base: &Url, raw: &str) -> Result<(), Error> {
        self.media = Some(join(base, raw)?);
        Ok(())
    }
    fn info(&self, l: &Link) -> Result<Info, Error> {
        let resumable = !matches!(
            l.site,
            "eroprofile.com" | "fastshare.cloud" | "fantasymassage.com"
        );
        let max_chunks = match l.site {
            "fyptt.to" => 2,
            "omfo.space" => 1,
            "imdb.com" if l.url.path().starts_with("/video/") => 1,
            _ if !resumable => 1,
            _ => MAX_CHUNKS,
        };
        Ok(Info {
            id: l.key(),
            canonical: l.url.to_string(),
            site: l.site,
            name: safe_component(&decode(&self.name)).ok_or(Error::Protocol)?,
            size: self.size,
            resumable,
            max_chunks,
        })
    }
}

fn join(base: &Url, raw: &str) -> Result<Url, Error> {
    if raw.trim().is_empty() {
        return Err(Error::Protocol);
    }
    base.join(&decode(raw.trim()))
        .map_err(|_| Error::InvalidUrl)
}
fn allowed(site: &str, d: &str) -> bool {
    links::pages(site)(d)
        || match site {
            "imdb.com" => [
                "media-amazon.com",
                "imdb-video.media-imdb.com",
                "ssl-images-amazon.com",
            ]
            .iter()
            .any(|h| on_domain(d, h)),
            _ => false,
        }
}
fn scope() -> Scope {
    Scope {
        label: "Wave4D",
        loopback_var: LOOPBACK_VAR,
        media: |d| ALL_DOMAINS.iter().any(|h| allowed(h, d)),
        plain_media: false,
    }
}
fn validate(site: &str, u: &Url) -> Result<(), Error> {
    if u.scheme() != "https"
        || u.port().is_some()
        || u.password().is_some()
        || !u.username().is_empty()
        || !u.host_str().is_some_and(|d| allowed(site, d))
    {
        return Err(Error::InvalidUrl);
    }
    if rx!(r"\.(?:m3u8|mpd)(?:$|[?#])").is_match(u.as_str()) {
        return Err(Error::Unsupported);
    }
    Ok(())
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    let l = links::parse(url).ok_or(Error::InvalidUrl)?;
    let api = Net::new(scope())?;
    let mut web = Session::new(&api as &dyn Api, Some(cancel), links::pages(l.site));
    let item = pages::load(&l, &mut web, false)?;
    if !matches!(
        l.site,
        "eroprofile.com" | "fyptt.to" | "imdb.com" | "definebabe.com" | "definefetish.com"
    ) {
        return item.info(&l);
    }
    let mut file = File::from_item(l, item, &web, cancel)?;
    let mut headers = HeaderMap::new();
    headers.insert(header::RANGE, HeaderValue::from_static("bytes=0-511"));
    let response = file.download(&api, &headers)?;
    file.info.size = match response.status().as_u16() {
        200 => response
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()?.parse().ok()),
        206 => response.headers().get(header::CONTENT_RANGE).and_then(|v| {
            match crate::contentrange::ContentRange::try_from(v).ok()? {
                crate::contentrange::ContentRange::Satisfied(segment) => segment.total(),
                crate::contentrange::ContentRange::Unsatisfied { .. } => None,
            }
        }),
        _ => return Err(Error::Protocol),
    };
    Ok(file.info)
}
impl File {
    pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
        check(url, cancel)
    }
    pub fn open(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::resolve(url, cancel)
    }
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        let l = links::parse(url).ok_or(Error::InvalidUrl)?;
        let api = Net::new(scope())?;
        let mut web = Session::new(&api as &dyn Api, Some(cancel), links::pages(l.site));
        let item = pages::load(&l, &mut web, true)?;
        Self::from_item(l, item, &web, cancel)
    }
    fn from_item(l: Link, item: Item, web: &Web<'_>, cancel: &CancelToken) -> Result<Self, Error> {
        let info = item.info(&l)?;
        let media = item.media.ok_or(Error::Protocol)?;
        validate(l.site, &media)?;
        Ok(Self {
            info,
            media,
            post: item.post,
            referer: web.last_url().cloned().unwrap_or(l.url),
            cookies: web.cookies(),
            cancel: cancel.clone(),
        })
    }
    #[must_use]
    pub fn name(&self) -> &str {
        &self.info.name
    }
    #[must_use]
    pub fn id(&self) -> &str {
        &self.info.id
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
    pub fn get(&self, client: &Client, headers: &HeaderMap) -> io::Result<Response> {
        self.fetch(&Net::with_client(client.clone(), scope()), headers)
    }
    pub(crate) fn fetch(&self, api: &dyn Api, headers: &HeaderMap) -> io::Result<Response> {
        self.download(api, headers).map_err(io::Error::other)
    }
    fn download(&self, api: &dyn Api, headers: &HeaderMap) -> Result<Response, Error> {
        let mut url = self.media.clone();
        let mut post = self.post.clone();
        let mut cookies = self.cookies.clone();
        let mut headers = headers.clone();
        headers.insert(
            header::REFERER,
            HeaderValue::from_str(self.referer.as_str()).map_err(|_| Error::InvalidUrl)?,
        );
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            validate(self.info.site, &url)?;
            let cookie = cookies.header_for(&url);
            let response = match &post {
                Some(body) => api.post(&url, &headers, body.clone(), cookie),
                None => api.get(&url, &headers, cookie),
            }
            .map_err(|_| Error::Network)?;
            cookies.absorb(&url, response.headers());
            if let Some(s) = crate::retry::response_delay(&response) {
                return Err(delay(s));
            }
            let code = response.status().as_u16();
            if let Some(next) = hostweb::redirect(response.status(), response.headers(), &url) {
                if !matches!(code, 307 | 308) {
                    post = None;
                }
                url = next?;
                continue;
            }
            match code {
                416 => return Ok(response),
                403 | 404 if self.info.site == "download.ru" => return Err(delay(3600)),
                200 | 206 => return checked_body(response),
                _ => return Err(status(code)),
            }
        }
        Err(Error::Protocol)
    }
}
fn status(code: u16) -> Error {
    match code {
        404 | 410 => Error::NotFound,
        401 => Error::AccountRequired,
        403 | 451 => Error::Restricted,
        429 => Error::RateLimited(None),
        500..=599 => Error::Network,
        _ => Error::Protocol,
    }
}
fn checked_body(response: Response) -> Result<Response, Error> {
    let mime = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if mime.contains("mpegurl") || mime.contains("dash+xml") {
        return Err(Error::Unsupported);
    }
    if mime.contains("html") || mime.contains("json") {
        return Err(Error::Protocol);
    }
    let (parts, mut body) = response.into_parts();
    let mut prefix = Vec::new();
    body.by_ref()
        .take(512)
        .read_to_end(&mut prefix)
        .map_err(|_| Error::Io)?;
    let text = String::from_utf8_lossy(&prefix);
    if rx!(r"^\s*(?:#EXTM3U|(?:<\?xml[^>]*>\s*)?<MPD\b)").is_match(&text) {
        return Err(Error::Unsupported);
    }
    if prefix.is_empty()
        || rx!(r"^\s*(?:<!doctype|<html|<head|<body|<script|<title|<form)").is_match(&text)
    {
        return Err(Error::Protocol);
    }
    Ok(http::Response::from_parts(
        parts,
        Box::new(io::Cursor::new(prefix).chain(body)),
    ))
}
