mod images;
mod links;
mod pages;
#[cfg(test)]
mod tests;

use crate::{
    hostweb::{
        self, Api, CookieJar, Fault, Method, Net, Page, Scope, Session,
        text::{decode, first, rx, safe_component},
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
use std::io::{self, Read};

pub const LOOPBACK_VAR: &str = "JD_HOSTS_GALLERIES_LOOPBACK_PORT";
pub const MAX_CHUNKS: usize = crate::providers::DIRECT_MAX_CHUNKS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Invalid host response or URL")]
    Invalid,
    #[error("File not found")]
    Missing,
    #[error("Account or password required")]
    Private,
    #[error("Browser verification required")]
    Captcha,
    #[error("Request failed")]
    Request,
    #[error("Temporarily unavailable for {0} seconds")]
    Unavailable(u64),
    #[error("Cancelled")]
    Cancelled,
    #[error("Unsupported media format")]
    Unsupported,
}
impl From<Fault> for Error {
    fn from(value: Fault) -> Self {
        match value {
            Fault::Invalid => Self::Invalid,
            Fault::Request => Self::Request,
            Fault::Cancelled => Self::Cancelled,
            Fault::Delayed(s) => Self::Unavailable(s),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub name: String,
    pub size: Option<u64>,
    pub available: bool,
}

type Web<'a> = Session<'a, dyn Api + 'a>;

#[derive(Clone)]
pub struct File {
    info: Info,
    id: String,
    host: &'static str,
    media: Url,
    local: Option<std::sync::Arc<[u8]>>,
    referer: Url,
    cookies: CookieJar,
    cancel: CancelToken,
}

struct Item {
    name: String,
    size: Option<u64>,
    media: Url,
    local: Option<std::sync::Arc<[u8]>>,
}

fn scope() -> Scope {
    Scope {
        label: "Galleries",
        loopback_var: LOOPBACK_VAR,
        media: |h| ALL_DOMAINS.iter().any(|d| links::allowed(d, h)),
        plain_media: false,
    }
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    check_with(&Net::new(scope())?, url, cancel)
}

fn check_with(api: &dyn Api, url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    let mut file = File::resolve_with(api, url, cancel)?;
    if file.media == file.referer && file.local.is_none() {
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, HeaderValue::from_static("bytes=0-0"));
        let response = file.download(api, &headers)?;
        if response.status() == http::StatusCode::RANGE_NOT_SATISFIABLE {
            return Err(Error::Invalid);
        }
        file.info.size = if response.status() == http::StatusCode::PARTIAL_CONTENT {
            response
                .headers()
                .get(header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok()?.rsplit_once('/')?.1.parse().ok())
        } else {
            response
                .headers()
                .get(header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok()?.parse().ok())
        };
    }
    Ok(file.info)
}

impl File {
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::open(url, cancel)
    }
    pub fn open(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::resolve_with(&Net::new(scope())?, url, cancel)
    }
    pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
        check(url, cancel)
    }
    fn resolve_with(api: &dyn Api, url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        let link = links::parse(url).ok_or(Error::Invalid)?;
        let mut web = Session::new(api, Some(cancel), links::pages(link.host));
        web.check()?;
        let item = pages::read(&link, &mut web)?;
        check_media(link.host, &item.media)?;
        Ok(Self {
            info: Info {
                name: safe_component(&item.name).ok_or(Error::Invalid)?,
                size: item.size,
                available: true,
            },
            id: link_id(url).ok_or(Error::Invalid)?,
            host: link.host,
            media: item.media,
            local: item.local,
            referer: link.url,
            cookies: web.cookies(),
            cancel: cancel.clone(),
        })
    }
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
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
        self.local.is_none()
            && !matches!(self.host, "pichost.biz" | "deviantart.com")
            && !(self.host == "imagefap.com" && self.referer.path().starts_with("/photo/"))
    }
    #[must_use]
    pub fn max_chunks(&self, requested: usize) -> usize {
        let cap = match self.host {
            "dirtyship.com" | "rec-tube.com" => MAX_CHUNKS,
            "8muses.com" | "imagefap.com" if self.resumable() => MAX_CHUNKS,
            "livemixtapes.com" if self.referer.path().starts_with("/play/") => MAX_CHUNKS,
            "flickr.com" if rx!(r"\.mp4$").is_match(self.media.path()) => MAX_CHUNKS,
            "crazyshit.com" => 2,
            _ => 1,
        };
        requested.clamp(1, cap)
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
        if let Some(data) = &self.local {
            return http::Response::builder()
                .header(header::CONTENT_LENGTH, data.len())
                .header(
                    header::CONTENT_TYPE,
                    if self.referer.path().ends_with("/ugoira_meta") {
                        "application/json"
                    } else {
                        "text/plain; charset=utf-8"
                    },
                )
                .body(Box::new(io::Cursor::new(std::sync::Arc::clone(data))) as crate::probe::Body)
                .map_err(|_| Error::Invalid);
        }
        let mut url = self.media.clone();
        let mut jar = self.cookies.clone();
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            check_media(self.host, &url)?;
            let mut request = headers.clone();
            let mut referer = self.referer.clone();
            referer.set_fragment(None);
            if referer.origin() != url.origin() {
                referer.set_path("/");
                referer.set_query(None);
            }
            request.insert(
                header::REFERER,
                HeaderValue::from_str(referer.as_str()).map_err(|_| Error::Invalid)?,
            );
            let response = api
                .get(&url, &request, jar.header_for(&url))
                .map_err(|_| Error::Request)?;
            jar.absorb(&url, response.headers());
            if let Some(wait) = crate::retry::response_delay(&response) {
                return Err(Error::Unavailable(wait));
            }
            if let Some(next) = hostweb::redirect(response.status(), response.headers(), &url) {
                url = next?;
                continue;
            }
            match response.status().as_u16() {
                404 | 410 => return Err(Error::Missing),
                401 | 403 => return Err(Error::Private),
                429 | 503 => return Err(Error::Unavailable(300)),
                416 => return Ok(response),
                200 | 206 => {}
                _ => return Err(Error::Request),
            }
            let mime = response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_ascii_lowercase();
            if mime.contains("html")
                || mime.contains("json")
                || mime.contains("xml")
                || mime.starts_with("text/")
            {
                return Err(Error::Invalid);
            }
            if mime.contains("mpegurl") || mime.contains("dash") {
                return Err(Error::Unsupported);
            }
            return checked_body(response);
        }
        Err(Error::Invalid)
    }
}

fn checked_body(response: Response) -> Result<Response, Error> {
    let (parts, mut stream) = response.into_parts();
    let mut prefix = Vec::new();
    stream
        .by_ref()
        .take(256)
        .read_to_end(&mut prefix)
        .map_err(|_| Error::Request)?;
    let start = String::from_utf8_lossy(&prefix);
    let start = start.trim_start_matches('\u{feff}').trim_start();
    if rx!(r"^<(?:!doctype\s+html|html|head|body|script|title)\b").is_match(start) {
        return Err(Error::Invalid);
    }
    if start.starts_with("#EXTM3U") {
        return Err(Error::Unsupported);
    }
    Ok(http::Response::from_parts(
        parts,
        Box::new(io::Cursor::new(prefix).chain(stream)),
    ))
}

fn check_media(host: &str, url: &Url) -> Result<(), Error> {
    if url.scheme() != "https"
        || url.port().is_some()
        || url.password().is_some()
        || !url.username().is_empty()
        || !url.host_str().is_some_and(|h| links::allowed(host, h))
    {
        return Err(Error::Invalid);
    }
    if rx!(r"\.(?:m3u8|mpd)$").is_match(url.path()) {
        return Err(Error::Unsupported);
    }
    if url.path().contains("/frame-thumb/") || url.path() == "/removed.png" {
        return Err(Error::Missing);
    }
    Ok(())
}
