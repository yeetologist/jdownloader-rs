mod extract;
mod links;
mod resolve;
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
use std::io::{self, Read};

pub const LOOPBACK_VAR: &str = "JD_HOSTS_VIDEO_LOOPBACK_PORT";
pub const MAX_CHUNKS: usize = crate::providers::DIRECT_MAX_CHUNKS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Invalid host response or URL")]
    Invalid,
    #[error("File not found")]
    Missing,
    #[error("Account or password required")]
    Private,
    #[error("Unavailable in this region")]
    GeoBlocked,
    #[error("Account required")]
    Account,
    #[error("Browser verification required")]
    Captcha,
    #[error("Request failed")]
    Request,
    #[error("Temporarily unavailable for {0} seconds")]
    Unavailable(u64),
    #[error("Cancelled")]
    Cancelled,
    #[error("Stream requires a media downloader")]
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

#[derive(Clone)]
pub struct File {
    host: &'static str,
    id: String,
    info: Info,
    media: Url,
    referer: Url,
    cookies: CookieJar,
    cancel: CancelToken,
}

fn allowed(host: &str, domain: &str) -> bool {
    let cdns: &[&str] = match host {
        "streamable.com" => &["streamablecdn.com"],
        "hanime.tv" => &["hanimecdn.com", "hstream.moe", "hstream.tv"],
        "bitchute.com" => &["bitchute.net"],
        "redtube.com" | "youporn.com" | "tube8.com" | "pornhub.com" => {
            &["phncdn.com", "rdtcdn.com", "ypncdn.com", "t8cdn.com"]
        }
        "spankbang.com" => &["sb-cd.com", "spankbangcdn.com"],
        "tnaflix.com" => &["tnaflixcdn.com", "tnaflix.net"],
        "beeg.com" => &["externulls.com"],
        "eporner.com" => &["eporner.net", "epornercdn.com"],
        "xhamster.com" => &["xhcdn.com", "xhcdn.net", "xhcdn.video"],
        _ => &[],
    };
    links::belongs(host, domain) || cdns.iter().any(|d| on_domain(domain, d))
}

fn scope() -> Scope {
    Scope {
        label: "Video hosts",
        loopback_var: LOOPBACK_VAR,
        media: |d| ALL_DOMAINS.iter().any(|h| allowed(h, d)),
        plain_media: false,
    }
}

fn validate_media(host: &str, url: &Url) -> Result<(), Error> {
    if url.scheme() != "https"
        || url.port().is_some()
        || url.password().is_some()
        || !url.username().is_empty()
        || !url.host_str().is_some_and(|h| allowed(host, h))
    {
        return Err(Error::Invalid);
    }
    Ok(())
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    check_with(&Net::new(scope())?, url, cancel)
}
fn check_with(api: &dyn Api, url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    let link = links::parse(url).ok_or(Error::Invalid)?;
    if matches!(link.host, "hanime.tv" | "yourupload.com" | "turbo.cr")
        && link.url.path() != "/api/download.php"
    {
        let mut session = Session::new(api, Some(cancel), links::pages(link.host));
        let page = session.page(Method::Get, &link.url)?;
        resolve::validate(&page)?;
        if link.host != "hanime.tv" {
            let mut player = extract::Player::default();
            player.scan(&page.url, &page.body);
            return player.metadata(&link, "mp4");
        }
        if !page.url.path().contains(&link.id) {
            return Err(Error::Missing);
        }
        return Ok(Info {
            name: safe_component(&format!("{}_1080p.mp4", link.id.replace('-', " ")))
                .ok_or(Error::Invalid)?,
            available: true,
            size: None,
        });
    }
    let file = File::open(api, url, cancel)?;
    if link.url.path() == "/api/download.php" {
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, HeaderValue::from_static("bytes=0-0"));
        file.download(api, &headers)?;
    }
    Ok(file.info)
}

impl File {
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::open(&Net::new(scope())?, url, cancel)
    }
    pub(crate) fn open(api: &dyn Api, url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        let link = links::parse(url).ok_or(Error::Invalid)?;
        let mut session = Session::new(api, Some(cancel), links::pages(link.host));
        session.check()?;
        let (info, media) = resolve::load(&link, &mut session)?;
        validate_media(link.host, &media)?;
        Ok(Self {
            host: link.host,
            id: link.key(),
            info,
            media,
            referer: link.url,
            cookies: session.cookies(),
            cancel: cancel.clone(),
        })
    }
    #[must_use]
    pub fn name(&self) -> &str {
        &self.info.name
    }
    #[must_use]
    pub fn id(&self) -> String {
        self.id.clone()
    }
    #[must_use]
    pub fn size(&self) -> Option<u64> {
        self.info.size
    }
    #[must_use]
    pub fn resumable(&self) -> bool {
        self.host != "streamable.com" && !self.referer.path().starts_with("/photo/")
    }
    #[must_use]
    pub fn max_chunks(&self, requested: usize) -> usize {
        let cap = match self.host {
            "bitchute.com" => 1,
            "tnaflix.com" => 2,
            _ if !self.resumable() => 1,
            _ => MAX_CHUNKS,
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
        let mut url = self.media.clone();
        let mut jar = self.cookies.clone();
        let mut headers = headers.clone();
        headers.insert(
            header::REFERER,
            HeaderValue::from_str(self.referer.as_str()).map_err(|_| Error::Invalid)?,
        );
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            validate_media(self.host, &url)?;
            let response = api
                .get(&url, &headers, jar.header_for(&url))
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
                451 => return Err(Error::GeoBlocked),
                429 => return Err(Error::Unavailable(300)),
                416 => return Ok(response),
                200 | 206 => {}
                _ => return Err(Error::Request),
            }
            if self.host == "yourupload.com"
                && response
                    .headers()
                    .get(header::ETAG)
                    .is_some_and(|v| v == r#"W/"3208b07-17e68b9dcf7""#)
            {
                return Err(Error::Missing);
            }
            return checked_body(
                response,
                self.referer.path().starts_with("/photo/") || self.id.contains("://gif/"),
            );
        }
        Err(Error::Invalid)
    }
}

fn checked_body(response: Response, image: bool) -> Result<Response, Error> {
    let mime = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if mime.contains("mpegurl") || mime.contains("dash+xml") {
        return Err(Error::Unsupported);
    }
    if !(mime.starts_with("video/")
        || matches!(
            mime.as_str(),
            "" | "application/octet-stream" | "binary/octet-stream"
        )
        || image
            && matches!(
                mime.as_str(),
                "image/jpeg" | "image/png" | "image/gif" | "image/webp"
            ))
    {
        return Err(Error::Invalid);
    }
    let (parts, mut body) = response.into_parts();
    let mut prefix = Vec::new();
    body.by_ref()
        .take(512)
        .read_to_end(&mut prefix)
        .map_err(|_| Error::Request)?;
    if prefix.is_empty()
        || rx!(r"^\s*(?:<!doctype|<html|<head|<body|<script|<title)")
            .is_match(&String::from_utf8_lossy(&prefix))
    {
        return Err(Error::Invalid);
    }
    Ok(http::Response::from_parts(
        parts,
        Box::new(io::Cursor::new(prefix).chain(body)),
    ))
}
