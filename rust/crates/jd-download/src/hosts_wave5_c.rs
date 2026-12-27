mod links;
mod pages;
#[cfg(test)]
mod tests;
mod video;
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
use std::{io, time::Duration};
pub const LOOPBACK_VAR: &str = "JD_HOSTS_WAVE5_C_ALLOW_LOOPBACK";
pub const MAX_CHUNKS: usize = crate::providers::DIRECT_MAX_CHUNKS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Invalid file URL")]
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
    #[error("Unexpected host response")]
    Protocol,
    #[error("I/O failure")]
    Io,
}
impl From<Fault> for Error {
    fn from(e: Fault) -> Self {
        match e {
            Fault::Invalid => Self::Protocol,
            Fault::Request => Self::Network,
            Fault::Cancelled => Self::Cancelled,
            Fault::Delayed(s) => delay(s),
        }
    }
}
fn delay(seconds: u64) -> Error {
    Error::RateLimited(Some(Duration::from_secs(seconds)))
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
type Web<'a> = Session<'a, dyn Api + 'a>;
struct Item {
    name: String,
    size: Option<u64>,
    media: Vec<String>,
}
impl Item {
    fn new(name: impl Into<String>, size: Option<u64>, media: Option<&str>) -> Self {
        Self {
            name: name.into(),
            size,
            media: media
                .filter(|m| !m.trim().is_empty())
                .map(String::from)
                .into_iter()
                .collect(),
        }
    }
}
fn scope() -> Scope {
    Scope {
        label: "Wave 5C",
        loopback_var: LOOPBACK_VAR,
        media: |h| ALL_DOMAINS.iter().any(|d| on_domain(h, d)) || on_domain(h, "video-src.com"),
        plain_media: false,
    }
}
fn status(code: u16) -> Result<(), Error> {
    match code {
        200..=299 => Ok(()),
        404 | 410 => Err(Error::NotFound),
        401 => Err(Error::AccountRequired),
        403 | 451 => Err(Error::Restricted),
        429 => Err(Error::RateLimited(None)),
        503 => Err(delay(300)),
        500.. => Err(Error::Network),
        _ => Err(Error::Protocol),
    }
}
fn checked(page: Page) -> Result<Page, Error> {
    if matches!(page.status, 200 | 403 | 503)
        && rx!(r#"cf-chl-|challenge-platform|cf-turnstile|g-recaptcha|h-captcha|captcha required"#)
            .is_match(&page.body)
    {
        return Err(Error::CaptchaRequired);
    }
    if page.status == 403
        && page
            .url
            .host_str()
            .is_some_and(|h| on_domain(h, "sproutvideo.com") || on_domain(h, "vids.io"))
    {
        return Err(Error::AccountRequired);
    }
    if page.status == 502
        && page
            .url
            .host_str()
            .is_some_and(|h| on_domain(h, "10drives.com"))
    {
        return Err(delay(300));
    }
    if page.status == 500
        && page
            .url
            .host_str()
            .is_some_and(|h| on_domain(h, "bdsmstreak.com"))
    {
        return Err(Error::NotFound);
    }
    status(page.status)?;
    if rx!(r"Guest download limit reached|Too many active connections").is_match(&page.body) {
        return Err(Error::RateLimited(None));
    }
    if rx!(r"File too big for guests|Sorry, this game is restricted|Tyto titulky jsou úplně nové")
        .is_match(&page.body)
        || rx!(r"premium.only|account required").is_match(&page.body)
    {
        return Err(Error::AccountRequired);
    }
    if rx!(r"This domain has been blocked|not available in your country").is_match(&page.body) {
        return Err(Error::Restricted);
    }
    Ok(page)
}
fn get(web: &mut Web<'_>, url: &Url) -> Result<Page, Error> {
    checked(web.page(Method::Get, url)?)
}
fn join(base: &Url, path: &str) -> Result<Url, Error> {
    base.join(path).map_err(|_| Error::Protocol)
}
fn json(page: &Page) -> Result<Value, Error> {
    serde_json::from_str(&page.body).map_err(|_| Error::Protocol)
}
fn field(value: &Value) -> Result<&str, Error> {
    value
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(Error::Protocol)
}
fn media_url(site: &str, url: Url) -> Result<Url, Error> {
    if url.scheme() != "https"
        || url.port().is_some()
        || url.password().is_some()
        || !url.username().is_empty()
        || !url.host_str().is_some_and(|h| links::allowed(site, h))
    {
        return Err(Error::InvalidUrl);
    }
    if rx!(r"\.(?:m3u8|mpd)$").is_match(url.path()) {
        return Err(Error::Unsupported);
    }
    Ok(url)
}

#[derive(Clone)]
pub struct File {
    info: Info,
    media: Vec<Url>,
    cookies: CookieJar,
    referer: Url,
    cancel: CancelToken,
}
pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    File::check(url, cancel)
}
impl File {
    pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
        Ok(Self::inspect(url, cancel, false)?.info)
    }
    pub fn open(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::resolve(url, cancel)
    }
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::inspect(url, cancel, true)
    }
    fn inspect(url: &Url, cancel: &CancelToken, download: bool) -> Result<Self, Error> {
        let mut link = links::link(url)?;
        let site = link.site;
        let net = Net::new(scope())?;
        let mut web = Session::new(&net as &dyn Api, Some(cancel), links::navigation(site));
        web.check()?;
        let item = pages::read(&mut link, &mut web, download)?;
        let referer = web.last_url().cloned().unwrap_or_else(|| link.url.clone());
        let mut media = Vec::new();
        let probe = matches!(
            site,
            "incestflix.com"
                | "uflash.tv"
                | "bdsmstreak.com"
                | "subsource.net"
                | "eyny.com"
                | "superporn.com"
                | "mydaddy.cc"
        );
        if download || probe {
            for raw in item.media {
                let mut target = join(&referer, &decode(&raw))?;
                if target.scheme() == "http" {
                    target.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
                }
                media.push(media_url(site, target)?);
            }
            if download && media.is_empty() {
                return Err(Error::Protocol);
            }
        }
        let resumable = !matches!(
            site,
            "mooncloud.site" | "titulky.com" | "subsource.net" | "aki-h.com"
        );
        let max_chunks = match site {
            "eyny.com" => 3,
            "uflash.tv" | "bdsmstreak.com" | "videq.com" | "romulation.org" => 1,
            _ if !resumable => 1,
            _ => MAX_CHUNKS,
        };
        let info = Info {
            id: link.id(),
            canonical: link.url.to_string(),
            site,
            name: safe_component(&item.name).ok_or(Error::Protocol)?,
            size: item.size,
            resumable,
            max_chunks,
        };
        let mut file = Self {
            info,
            media,
            cookies: web.cookies(),
            referer,
            cancel: cancel.clone(),
        };
        if !download
            && probe
            && let Some(url) = file.media.first()
        {
            file.info.size = file.probe_size(&net, url)?.or(file.info.size);
        }
        Ok(file)
    }
    fn probe_size(&self, api: &dyn Api, url: &Url) -> Result<Option<u64>, Error> {
        use crate::contentrange::{Decision, Request};
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, HeaderValue::from_static("bytes=0-0"));
        let response = self.request(api, &headers, url)?;
        let range = Request {
            start: 0,
            end_inclusive: Some(0),
            expected_total: None,
        };
        match range
            .decide(response.status(), response.headers())
            .map_err(|_| Error::Protocol)?
        {
            Decision::Restart { length } => Ok(length),
            Decision::Append(part) => Ok(part.total()),
            _ => Err(Error::Protocol),
        }
    }
    #[must_use]
    pub fn id(&self) -> &str {
        &self.info.id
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
    pub fn get(&self, client: &Client, headers: &HeaderMap) -> io::Result<Response> {
        self.fetch(&Net::with_client(client.clone(), scope()), headers)
    }
    pub(crate) fn fetch(&self, api: &dyn Api, headers: &HeaderMap) -> io::Result<Response> {
        let mut result = Err(Error::Protocol);
        for url in &self.media {
            result = self.request(api, headers, url);
            if !matches!(
                result,
                Err(Error::NotFound | Error::Network | Error::Protocol)
            ) || headers.contains_key(header::RANGE)
            {
                break;
            }
        }
        result.map_err(io::Error::other)
    }
    fn request(&self, api: &dyn Api, headers: &HeaderMap, start: &Url) -> Result<Response, Error> {
        let mut target = start.clone();
        let mut jar = self.cookies.clone();
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            let url = media_url(self.info.site, target)?;
            let mut request = headers.clone();
            let mut referer = self.referer.clone();
            request.remove(header::COOKIE);
            if url.origin() != referer.origin() {
                request.remove(header::AUTHORIZATION);
                referer.set_path("/");
                referer.set_query(None);
            }
            request.insert(
                header::REFERER,
                HeaderValue::from_str(referer.as_str()).map_err(|_| Error::Protocol)?,
            );
            request.insert(
                header::ACCEPT_ENCODING,
                HeaderValue::from_static("identity"),
            );
            let response = api
                .get(&url, &request, jar.header_for(&url))
                .map_err(|_| Error::Network)?;
            jar.absorb(&url, response.headers());
            if let Some(s) = crate::retry::response_delay(&response) {
                return Err(delay(s));
            }
            if let Some(next) = hostweb::redirect(response.status(), response.headers(), &url) {
                target = next?;
                continue;
            }
            if matches!(response.status().as_u16(), 403 | 404) {
                match self.info.site {
                    "titulky.com" | "10drives.com" => return Err(delay(300)),
                    "superporn.com" | "mydaddy.cc" => return Err(delay(3600)),
                    _ => (),
                }
            }
            return validate(response);
        }
        Err(Error::Protocol)
    }
}
fn validate(response: Response) -> Result<Response, Error> {
    let code = response.status().as_u16();
    if code == 416 {
        return Ok(response);
    }
    status(code)?;
    let mime = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if mime.contains("mpegurl") || mime.contains("dash+xml") {
        return Err(Error::Unsupported);
    }
    let attachment = response
        .headers()
        .get(header::CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().starts_with("attachment"));
    if !matches!(code, 200 | 206)
        || mime.contains("html")
        || mime.contains("json")
        || mime.contains("javascript")
        || (!attachment && (mime.is_empty() || mime.starts_with("text/")))
    {
        return Err(Error::Protocol);
    }
    Ok(response)
}
