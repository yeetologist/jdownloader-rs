mod links;
mod pages;
mod pikpak;
mod rest;
#[cfg(test)]
mod tests;

use crate::{
    hostweb::{
        self, Api, CookieJar, Fault, Method, Net, Page, Scope, Session,
        text::{decode, first, rx, safe_component, size, url_name},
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
use serde_json::{Value, json};
use std::io;

pub const LOOPBACK_VAR: &str = "JD_HOSTS_FRESH_FILES_LOOPBACK_PORT";
pub const MAX_CHUNKS: usize = crate::providers::DIRECT_MAX_CHUNKS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Invalid host response or URL")]
    Invalid,
    #[error("File not found")]
    Missing,
    #[error("Account required")]
    Account,
    #[error("Premium account required")]
    Premium,
    #[error("File password required")]
    Password,
    #[error("Browser verification required")]
    Captcha,
    #[error("Request failed")]
    Request,
    #[error("Rate limited for {0} seconds")]
    RateLimited(u64),
    #[error("Temporarily unavailable for {0} seconds")]
    Unavailable(u64),
    #[error("Cancelled")]
    Cancelled,
    #[error("Unsupported download method")]
    Unsupported,
    #[error("Only a preview is available")]
    Preview,
}
impl From<Fault> for Error {
    fn from(value: Fault) -> Self {
        match value {
            Fault::Invalid => Self::Invalid,
            Fault::Request => Self::Request,
            Fault::Cancelled => Self::Cancelled,
            Fault::Delayed(s) => Self::RateLimited(s),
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
struct Item {
    info: Info,
    media: Vec<Url>,
    post: Option<String>,
    chunks: usize,
}

impl Item {
    fn new(name: &str, bytes: Option<u64>) -> Result<Self, Error> {
        Ok(Self {
            info: Info {
                name: safe_component(name).ok_or(Error::Invalid)?,
                size: bytes,
                available: true,
            },
            media: Vec::new(),
            post: None,
            chunks: 1,
        })
    }
    fn direct(&mut self, raw: &str) -> Result<(), Error> {
        self.media
            .push(Url::parse(raw).map_err(|_| Error::Invalid)?);
        Ok(())
    }
}

fn scope() -> Scope {
    Scope {
        label: "Fresh files",
        loopback_var: LOOPBACK_VAR,
        media: |h| {
            ALL_DOMAINS
                .iter()
                .any(|site| links::pages(site)(h) || links::allowed(site, h))
        },
        plain_media: false,
    }
}
fn check_media(site: &str, url: &Url) -> Result<(), Error> {
    if url.scheme() != "https"
        || url.port().is_some()
        || url.password().is_some()
        || !url.username().is_empty()
        || !url.host_str().is_some_and(|h| links::allowed(site, h))
    {
        return Err(Error::Invalid);
    }
    Ok(())
}

fn validate(page: &Page) -> Result<(), Error> {
    match page.status {
        404 | 410 => Err(Error::Missing),
        _ if rx!("cf-chl-|challenge-platform|cf-turnstile").is_match(&page.body) => {
            Err(Error::Captcha)
        }
        401 | 403 => Err(Error::Account),
        429 => Err(Error::RateLimited(300)),
        500..=599 => Err(Error::Unavailable(300)),
        200..=299 => Ok(()),
        _ => Err(Error::Request),
    }
}

fn wait(web: &Web<'_>, ms: u64) -> Result<(), Error> {
    if ms > 120_000 {
        return Err(Error::Unavailable(ms.div_ceil(1000)));
    }
    web.pause(ms / 1000)?;
    let mut remaining = ms % 1000;
    while remaining > 0 {
        let step = remaining.min(250);
        web.api.pause(std::time::Duration::from_millis(step));
        web.check()?;
        remaining -= step;
    }
    Ok(())
}

fn inspect(
    api: &dyn Api,
    url: &Url,
    cancel: &CancelToken,
    download: bool,
    token: Option<&str>,
) -> Result<(Item, CookieJar, Link), Error> {
    let link = links::parse(url).ok_or(Error::Invalid)?;
    let mut web = Session::new(api, Some(cancel), links::pages(link.host));
    web.check()?;
    let item = match link.host {
        "mypikpak.com" => pikpak::read(&link, &mut web, download)?,
        "chunkzer.com" => rest::chunkzer(&link, &mut web, download)?,
        "vidara.to" | "firestream.to" => rest::video(&link, &mut web, download)?,
        "data.hu" => rest::data(&link, &mut web, download, token)?,
        _ => pages::read(&link, &mut web, download, token)?,
    };
    for media in &item.media {
        check_media(link.host, media)?;
    }
    if download && item.media.is_empty() {
        return Err(Error::Invalid);
    }
    Ok((item, web.cookies(), link))
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    Ok(inspect(&Net::new(scope())?, url, cancel, false, None)?
        .0
        .info)
}

#[derive(Clone)]
pub struct File {
    item: Item,
    id: String,
    host: &'static str,
    referer: Url,
    cookies: CookieJar,
    cancel: CancelToken,
}
impl File {
    pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
        check(url, cancel)
    }
    pub fn open(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::resolve(url, cancel)
    }
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::resolve_with(&Net::new(scope())?, url, cancel, None)
    }
    pub fn with_captcha(url: &Url, cancel: &CancelToken, token: &str) -> Result<Self, Error> {
        Self::resolve_with(&Net::new(scope())?, url, cancel, Some(token))
    }
    fn resolve_with(
        api: &dyn Api,
        url: &Url,
        cancel: &CancelToken,
        token: Option<&str>,
    ) -> Result<Self, Error> {
        let (item, cookies, link) = inspect(
            api,
            url,
            cancel,
            true,
            token.filter(|s| !s.trim().is_empty()),
        )?;
        Ok(Self {
            item,
            id: link.id(),
            host: link.host,
            referer: link.url,
            cookies,
            cancel: cancel.clone(),
        })
    }
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }
    #[must_use]
    pub fn name(&self) -> &str {
        &self.item.info.name
    }
    #[must_use]
    pub fn size(&self) -> Option<u64> {
        self.item.info.size
    }
    #[must_use]
    pub fn resumable(&self) -> bool {
        !matches!(
            self.host,
            "upstore.net"
                | "mountfile.net"
                | "uploadgig.com"
                | "uploader.jp"
                | "file-upload.net"
                | "vidara.to"
        )
    }
    #[must_use]
    pub fn max_chunks(&self, requested: usize) -> usize {
        requested.clamp(1, self.item.chunks.clamp(1, MAX_CHUNKS))
    }
    #[must_use]
    pub fn is_hls(&self) -> bool {
        self.host == "vidara.to"
    }
    #[must_use]
    pub fn current_url(&self) -> Option<Url> {
        self.item.media.first().cloned()
    }
    #[must_use]
    pub fn referer(&self) -> &str {
        self.referer.as_str()
    }
    pub fn get(&self, client: &Client, headers: &HeaderMap) -> io::Result<Response> {
        self.fetch(&Net::with_client(client.clone(), scope()), headers)
    }
    pub(crate) fn fetch(&self, api: &dyn Api, headers: &HeaderMap) -> io::Result<Response> {
        if self.is_hls() {
            return Err(io::Error::other(Error::Unsupported));
        }
        for url in &self.item.media {
            match self.download(api, headers, url) {
                Err(Error::Missing | Error::Request) if self.host == "androidfilehost.com" => {}
                result => return result.map_err(io::Error::other),
            }
        }
        Err(io::Error::other(Error::Unavailable(180)))
    }

    fn download(&self, api: &dyn Api, headers: &HeaderMap, start: &Url) -> Result<Response, Error> {
        let mut url = start.clone();
        let mut jar = if self.host == "mypikpak.com" {
            CookieJar::default()
        } else {
            self.cookies.clone()
        };
        let mut post = self.item.post.as_ref();
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            check_media(self.host, &url)?;
            if self.host == "data.hu" && url.path() == "/only_premium.php" {
                return Err(Error::Premium);
            }
            let mut request = headers.clone();
            let mut referer = self.referer.clone();
            if referer.origin() != url.origin() {
                referer.set_path("/");
                referer.set_query(None);
                request.remove(header::AUTHORIZATION);
                request.remove(header::COOKIE);
            }
            request.insert(
                header::REFERER,
                HeaderValue::from_str(referer.as_str()).map_err(|_| Error::Invalid)?,
            );
            let response = if let Some(body) = post {
                api.post(&url, &request, body.clone(), jar.header_for(&url))
            } else {
                api.get(&url, &request, jar.header_for(&url))
            }
            .map_err(|_| Error::Request)?;
            jar.absorb(&url, response.headers());
            if let Some(delay) = crate::retry::response_delay(&response) {
                return Err(Error::RateLimited(delay));
            }
            if let Some(next) = hostweb::redirect(response.status(), response.headers(), &url) {
                if !matches!(response.status().as_u16(), 307 | 308) {
                    post = None;
                }
                url = next?;
                continue;
            }
            return self.validate_media(response, headers);
        }
        Err(Error::Invalid)
    }

    fn validate_media(&self, response: Response, headers: &HeaderMap) -> Result<Response, Error> {
        match response.status().as_u16() {
            403 | 404 | 503 if matches!(self.host, "uploader.jp" | "uploadgig.com") => {
                return Err(Error::Unavailable(3600));
            }
            401 | 403 if self.host == "chunkzer.com" => return Err(Error::Unavailable(60)),
            404 | 410 => return Err(Error::Missing),
            401 | 403 => return Err(Error::Account),
            429 if self.host == "chunkzer.com" => return Err(Error::RateLimited(30)),
            503 if self.host == "data.hu" => return Err(Error::Unavailable(60)),
            429 => return Err(Error::RateLimited(300)),
            500..=599 => return Err(Error::Unavailable(300)),
            416 => return Ok(response),
            200 | 206 => {}
            _ => return Err(Error::Request),
        }
        let mime = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|h| h.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let attachment = response
            .headers()
            .get(header::CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.to_ascii_lowercase().starts_with("attachment"));
        if mime.contains("html")
            || mime.contains("json")
            || mime.contains("mpegurl")
            || ((mime.is_empty() || mime.starts_with("text/") || mime.contains("javascript"))
                && !attachment)
        {
            return Err(Error::Invalid);
        }
        if self.host == "mypikpak.com"
            && headers
                .get(header::RANGE)
                .is_none_or(|r| r.as_bytes().ends_with(b"-"))
            && let Some(crate::contentrange::ContentRange::Satisfied(segment)) = response
                .headers()
                .get(header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok()?.parse().ok())
            && segment
                .total()
                .is_some_and(|total| segment.next_offset() < total)
        {
            return Err(Error::Preview);
        }
        Ok(response)
    }
}
