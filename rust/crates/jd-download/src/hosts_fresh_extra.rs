mod links;
mod pages;
mod player;
#[cfg(test)]
mod tests;
mod video;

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
use serde_json::Value;
use std::io::{self, BufRead};

pub const LOOPBACK_VAR: &str = "JD_HOSTS_FRESH_EXTRA_LOOPBACK_PORT";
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
    #[error("Stream or multiple files require a media downloader or selection")]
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
    referer: Url,
    cookies: CookieJar,
    cancel: CancelToken,
    resume: bool,
}

struct Item {
    name: String,
    size: Option<u64>,
    media: Option<Url>,
    cookies: Option<CookieJar>,
    resume: bool,
}

impl Item {
    fn new(name: &str, size: Option<u64>) -> Self {
        Self {
            name: name.to_owned(),
            size,
            media: None,
            cookies: None,
            resume: true,
        }
    }
    fn direct(&mut self, raw: &str) -> Result<(), Error> {
        self.media = Some(Url::parse(raw).map_err(|_| Error::Invalid)?);
        Ok(())
    }
}

fn scope() -> Scope {
    Scope {
        label: "Fresh extra",
        loopback_var: LOOPBACK_VAR,
        media: |h| ALL_DOMAINS.iter().any(|d| links::allowed(d, h)),
        plain_media: false,
    }
}

fn validate(page: &Page) -> Result<(), Error> {
    match page.status {
        404 | 410 => Err(Error::Missing),
        403 if page.url.host_str() == Some("forum.xda-developers.com") => {
            Err(Error::Unavailable(600))
        }
        403 if page.url.host_str() == Some("iframe.mediadelivery.net") => Err(Error::Missing),
        _ if rx!(r"cf-chl-|cf-turnstile|challenge-platform|h-captcha|frc-captcha")
            .is_match(&page.body) =>
        {
            Err(Error::Captcha)
        }
        401 | 403 => Err(Error::Private),
        429 | 503 => Err(Error::Unavailable(300)),
        200..=299 => Ok(()),
        _ => Err(Error::Request),
    }
}

fn inspect(
    api: &dyn Api,
    url: &Url,
    cancel: &CancelToken,
    download: bool,
) -> Result<(Item, CookieJar, Link), Error> {
    let mut link = links::parse(url).ok_or(Error::Invalid)?;
    let mut web = Session::new(api, Some(cancel), links::pages(link.host));
    web.check()?;
    let mut item = match link.host {
        "zbigz.com" | "discuss.eroscripts.com" => return Err(Error::Private),
        "fakku.net" if download => return Err(Error::Private),
        "fakku.net" => {
            let mut item = Item::new(&leaf(&link.url)?, None);
            item.media = Some(link.url.clone());
            item
        }
        "pbs.org" => video::pbs(&mut link, &mut web, download)?,
        "myspass.de" => video::myspass(&link, &mut web, download)?,
        "mediadelivery.net" => video::embed(&link, &mut web, download)?,
        _ => pages::read(&link, url, &mut web, download)?,
    };
    item.name = safe_component(&item.name).ok_or(Error::Invalid)?;
    if let Some(media) = &item.media {
        check_media(link.host, media)?;
    }
    let cookies = item.cookies.take().unwrap_or_else(|| web.cookies());
    Ok((item, cookies, link))
}

fn leaf(url: &Url) -> Result<String, Error> {
    url.path_segments()
        .and_then(Iterator::last)
        .and_then(url_name)
        .ok_or(Error::Invalid)
}

fn check_with(api: &dyn Api, url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    let (item, cookies, link) = inspect(api, url, cancel, false)?;
    if item.media.is_some()
        && (matches!(link.host, "heavy-r.com" | "youpic.com" | "fakku.net")
            || (link.host == "hearthis.at" && item.size.is_none())
            || link.host == "imx.to"
                && item
                    .media
                    .as_ref()
                    .is_some_and(|m| m.path().contains("/i/") && url.path().contains("/t/")))
    {
        let mut file = File::from_item(item, cookies, link, cancel)?;
        let mut headers = HeaderMap::new();
        if file.host == "hearthis.at" {
            headers.insert(header::RANGE, HeaderValue::from_static("bytes=0-"));
        }
        let response = file.download(api, &headers)?;
        file.info.size = response
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()?.parse().ok());
        return Ok(file.info);
    }
    Ok(Info {
        name: item.name,
        size: item.size,
        available: true,
    })
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    check_with(&Net::new(scope())?, url, cancel)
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
        let (item, cookies, link) = inspect(api, url, cancel, true)?;
        Self::from_item(item, cookies, link, cancel)
    }
    fn from_item(
        item: Item,
        cookies: CookieJar,
        link: Link,
        cancel: &CancelToken,
    ) -> Result<Self, Error> {
        Ok(Self {
            info: Info {
                name: item.name,
                size: item.size,
                available: true,
            },
            id: format!("{}://{}", link.host, link.fid),
            resume: item.resume,
            host: link.host,
            media: item.media.ok_or(Error::Invalid)?,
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
        &self.info.name
    }
    #[must_use]
    pub fn size(&self) -> Option<u64> {
        self.info.size
    }
    #[must_use]
    pub fn resumable(&self) -> bool {
        self.resume
    }
    #[must_use]
    pub fn max_chunks(&self, requested: usize) -> usize {
        requested.clamp(
            1,
            match self.host {
                "pbs.org" | "heavy-r.com" | "khinsider.com" | "filedon.co" => MAX_CHUNKS,
                _ => 1,
            },
        )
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
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            check_media(self.host, &url)?;
            let mut request = headers.clone();
            let mut referer = self.referer.clone();
            referer.set_fragment(None);
            if referer.origin() != url.origin() && !player::is_site(self.host) {
                referer.set_path("/");
                referer.set_query(None);
            }
            request.insert(
                header::REFERER,
                HeaderValue::from_str(referer.as_str()).map_err(|_| Error::Invalid)?,
            );
            if self.host == "myspass.de" {
                request
                    .entry(header::RANGE)
                    .or_insert(HeaderValue::from_static("bytes=0-"));
            }
            request.insert(
                header::ACCEPT_ENCODING,
                HeaderValue::from_static("identity"),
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
            return verify(self.host, response);
        }
        Err(Error::Invalid)
    }
}

fn verify(host: &str, response: Response) -> Result<Response, Error> {
    match (host, response.status().as_u16()) {
        ("forum.xda-developers.com", 403 | 410) => return Err(Error::Unavailable(600)),
        ("imx.to", 403 | 404 | 503) => return Err(Error::Unavailable(60)),
        ("filedon.co", 403 | 404) => return Err(Error::Unavailable(3600)),
        (h, 403 | 404) if player::is_site(h) => return Err(Error::Unavailable(3600)),
        (_, 404 | 410) => return Err(Error::Missing),
        (_, 401 | 403) => return Err(Error::Private),
        (_, 429 | 503) => return Err(Error::Unavailable(300)),
        (_, 416) => return Ok(response),
        (_, 200 | 206) => {}
        _ => return Err(Error::Request),
    }
    let mime = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    if mime.contains("mpegurl") {
        return Err(Error::Unsupported);
    }
    if mime.contains("html")
        || mime.contains("json")
        || mime.contains("xml")
        || mime.starts_with("text/")
    {
        let body = hostweb::read_text(response)?;
        if host == "forum.xda-developers.com"
            && rx!(r"download limit|rate limit|filename\s*:\s*</label>").is_match(&body)
        {
            return Err(Error::Unavailable(600));
        }
        if host == "khinsider.com"
            && rx!(r"due to large server expenses|mass download feature").is_match(&body)
        {
            return Err(Error::Private);
        }
        return Err(Error::Invalid);
    }
    let (parts, body) = response.into_parts();
    let mut reader = io::BufReader::new(body);
    let peek = reader.fill_buf().map_err(|_| Error::Request)?;
    let prefix = String::from_utf8_lossy(&peek[..peek.len().min(512)]);
    if rx!(r"^\x{feff}?\s*(?:<!doctype\s+html|<html\b|<head\b|<body\b)").is_match(&prefix) {
        return Err(Error::Invalid);
    }
    if prefix.trim_start().starts_with("#EXTM3U") {
        return Err(Error::Unsupported);
    }
    Ok(http::Response::from_parts(parts, Box::new(reader)))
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
    if rx!(r"\.m3u8$").is_match(url.path()) {
        return Err(Error::Unsupported);
    }
    Ok(())
}
