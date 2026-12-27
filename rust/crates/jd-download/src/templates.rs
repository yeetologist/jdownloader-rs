mod extract;
mod links;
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
use std::{io, sync::Arc};

pub const LOOPBACK_VAR: &str = "JD_TEMPLATES_LOOPBACK_PORT";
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
    #[error("Stream requires a media downloader")]
    Unsupported,
}
impl Error {
    #[must_use]
    pub const fn wait(self) -> Option<std::time::Duration> {
        match self {
            Self::Unavailable(s) => Some(std::time::Duration::from_secs(s)),
            _ => None,
        }
    }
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
enum Source {
    Text(Arc<[u8]>),
    Remote {
        url: Url,
        fallback: Option<Url>,
        hls: bool,
    },
}

#[derive(Clone)]
pub struct File {
    info: Info,
    source: Source,
    host: &'static str,
    cookies: CookieJar,
    referer: Url,
    cancel: CancelToken,
}

fn allowed(host: &str, domain: &str) -> bool {
    on_domain(domain, host)
        || match host {
            "video.fc2.com" => on_domain(domain, "fc2.com") || on_domain(domain, "fc2video.com"),
            "video.laxd.com" => on_domain(domain, "laxd.com"),
            "xvideos.com" | "xnxx.com" | "xnxx.gold" => [
                "xvideos-cdn.com",
                "xvideos.com",
                "xnxx.com",
                "xvideos.red",
                "xnxx-cdn.com",
            ]
            .iter()
            .any(|d| on_domain(domain, d)),
            _ => false,
        }
}

fn scope() -> Scope {
    Scope {
        label: "Templates",
        loopback_var: LOOPBACK_VAR,
        media: |h| ALL_DOMAINS.iter().any(|d| allowed(d, h)),
        plain_media: false,
    }
}

fn validate(page: &Page) -> Result<(), Error> {
    match page.status {
        404 | 410 => Err(Error::Missing),
        _ if rx!(r"cf-chl-|cf-turnstile|frc-captcha|g-recaptcha|h-captcha|challenge-platform")
            .is_match(&page.body) =>
        {
            Err(Error::Captcha)
        }
        401 | 403 => Err(Error::Private),
        200..=299 => Ok(()),
        _ => Err(Error::Request),
    }
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    Ok(File::resolve(url, cancel)?.info)
}

impl File {
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::resolve_with(&Net::new(scope())?, url, cancel)
    }

    fn resolve_with(api: &dyn Api, url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        let link = links::parse(url).ok_or(Error::Invalid)?;
        let mut session = Session::new(api, Some(cancel), links::pages(link.host));
        let page = session.page(Method::Get, &link.url)?;
        validate(&page)?;
        let (name, source) = match link.host {
            "anotepad.com" | "pastebin.com" | "paste2.org" => extract::paste(&link, &page)?,
            "video.fc2.com" | "video.laxd.com" => extract::fc2(&link, &page, &mut session)?,
            "xvideos.com" | "xnxx.com" | "xnxx.gold" => extract::video(&link, page, &mut session)?,
            _ => extract::image(&link, page, &mut session)?,
        };
        let size = match &source {
            Source::Text(data) => Some(data.len() as u64),
            Source::Remote { .. } => None,
        };
        Ok(Self {
            info: Info {
                name: safe_component(&name).ok_or(Error::Invalid)?,
                size,
                available: true,
            },
            source,
            host: link.host,
            cookies: session.cookies(),
            referer: link.url,
            cancel: cancel.clone(),
        })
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
    pub fn max_chunks(&self, requested: usize) -> usize {
        let cap = match self.host {
            "video.fc2.com" | "video.laxd.com" if !self.is_hls() => 4,
            "xvideos.com" | "xnxx.com" | "xnxx.gold" if !self.is_hls() => MAX_CHUNKS,
            _ => 1,
        };
        requested.clamp(1, cap)
    }

    #[must_use]
    pub fn is_hls(&self) -> bool {
        matches!(self.source, Source::Remote { hls: true, .. })
    }

    #[must_use]
    pub fn current_url(&self) -> Option<Url> {
        match &self.source {
            Source::Remote { url, .. } => Some(url.clone()),
            Source::Text(_) => None,
        }
    }

    #[must_use]
    pub fn referer(&self) -> &str {
        self.referer.as_str()
    }

    pub fn get(&self, client: &Client, headers: &HeaderMap) -> io::Result<Response> {
        self.fetch(&Net::with_client(client.clone(), scope()), headers)
    }

    pub(crate) fn fetch(&self, api: &dyn Api, headers: &HeaderMap) -> io::Result<Response> {
        if self.cancel.is_cancelled() {
            return Err(io::Error::other(Error::Cancelled));
        }
        match &self.source {
            Source::Text(bytes) => http::Response::builder()
                .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
                .header(header::CONTENT_LENGTH, bytes.len())
                .body(Box::new(io::Cursor::new(Arc::clone(bytes))) as crate::probe::Body)
                .map_err(io::Error::other),
            Source::Remote { hls: true, .. } => Err(io::Error::other(Error::Unsupported)),
            Source::Remote { url, fallback, .. } => {
                let mut headers = headers.clone();
                if !self.host.starts_with("video.") {
                    headers.insert(
                        header::REFERER,
                        HeaderValue::from_str(self.referer()).map_err(io::Error::other)?,
                    );
                }
                let result = self.download(api, url, &headers);
                match (result, fallback) {
                    (Err(Error::Invalid | Error::Missing), Some(next)) => {
                        self.download(api, next, &headers)
                    }
                    (other, _) => other,
                }
                .map_err(io::Error::other)
            }
        }
    }

    fn download(&self, api: &dyn Api, start: &Url, headers: &HeaderMap) -> Result<Response, Error> {
        let mut url = start.clone();
        let mut jar = self.cookies.clone();
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            check_media(self.host, &url)?;
            if matches!(url.path(), "/noimage.php" | "/randomImage.php") {
                return Err(Error::Missing);
            }
            let response = api
                .get(&url, headers, jar.header_for(&url))
                .map_err(|_| Error::Request)?;
            jar.absorb(&url, response.headers());
            if let Some(wait) = crate::retry::response_delay(&response) {
                return Err(Error::Unavailable(wait));
            }
            if let Some(next) = hostweb::redirect(response.status(), response.headers(), &url) {
                url = next?;
                continue;
            }
            let mime = response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_ascii_lowercase();
            match response.status().as_u16() {
                404 | 410 => return Err(Error::Missing),
                401 | 403 => return Err(Error::Private),
                429 => return Err(Error::Unavailable(300)),
                416 => return Ok(response),
                200 | 206 => {}
                _ => return Err(Error::Request),
            }
            if mime.contains("html")
                || mime.contains("json")
                || mime.contains("mpegurl")
                || (mime.starts_with("text/") && self.host != "pastebin.com")
            {
                return Err(Error::Invalid);
            }
            return Ok(response);
        }
        Err(Error::Invalid)
    }
}

fn check_media(host: &str, url: &Url) -> Result<(), Error> {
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
