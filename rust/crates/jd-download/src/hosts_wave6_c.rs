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
pub const LOOPBACK_VAR: &str = "JD_HOSTS_WAVE6_C_ALLOW_LOOPBACK";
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
    media: Option<String>,
}
impl Item {
    fn new(name: impl Into<String>, size: Option<u64>, media: Option<&str>) -> Self {
        Self {
            name: name.into(),
            size,
            media: media.filter(|v| !v.trim().is_empty()).map(String::from),
        }
    }
}
fn scope() -> Scope {
    Scope {
        label: "Wave 6C",
        loopback_var: LOOPBACK_VAR,
        media: |h| ALL_DOMAINS.iter().any(|d| on_domain(h, d)),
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
    match (page.url.host_str(), page.status) {
        (Some(h), 400) if on_domain(h, "imgsrc.ru") => return Err(delay(600)),
        (Some(h), 400) if on_domain(h, "gettr.com") => return Err(Error::NotFound),
        (Some(h), 403) if on_domain(h, "wallhaven.cc") => return Err(Error::AccountRequired),
        _ => status(page.status)?,
    }
    if rx!(r"premium.only|only for premium users|account required|login required")
        .is_match(&page.body)
    {
        return Err(Error::AccountRequired);
    }
    if rx!(r"not available in your country|geo.blocked|requires password|enter password to continue|protected (?:it|his work) from unauthorized access").is_match(&page.body) {
        return Err(Error::Restricted);
    }
    if rx!(r"file not found!|This video was deleted|Sorry\.\.\. Video is private|The video you requested does not exist|video_noexist\.png|marked as private by the uploader|<title> - Funny Videos \| Cracked\.com|404\s*-\s*Not Found Sorry!\s*-\s*wallhaven").is_match(&page.body) {
        return Err(Error::NotFound);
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
    if rx!(r"\.(?:m3u8|mpd)$").is_match(url.path()) {
        return Err(Error::Unsupported);
    }
    if url.scheme() != "https"
        || url.port().is_some()
        || url.password().is_some()
        || !url.username().is_empty()
        || !url.host_str().is_some_and(|h| links::pages(site)(h))
    {
        return Err(Error::InvalidUrl);
    }
    Ok(url)
}

#[derive(Clone)]
pub struct File {
    info: Info,
    media: Option<Url>,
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
        Self::inspect_link(links::link(url)?, cancel, download, None)
    }
    pub fn from_rtbf(
        url: &Url,
        cancel: &CancelToken,
        id: &str,
        filename: &str,
        direct: &Url,
    ) -> Result<Self, Error> {
        let link = links::link(url)?;
        if link.site != "rtbf.be" || id.is_empty() {
            return Err(Error::InvalidUrl);
        }
        if direct.path().contains("/drm/") {
            return Err(Error::Restricted);
        }
        let mut file = Self::inspect_link(
            link,
            cancel,
            true,
            Some(Item::new(filename, None, Some(direct.as_str()))),
        )?;
        file.info.id = id.into();
        Ok(file)
    }
    fn inspect_link(
        link: Link,
        cancel: &CancelToken,
        download: bool,
        provided: Option<Item>,
    ) -> Result<Self, Error> {
        let site = link.site;
        let net = Net::new(scope())?;
        let mut web = Session::new(&net as &dyn Api, Some(cancel), links::pages(site));
        web.check()?;
        let item = match provided {
            Some(item) => item,
            None => pages::read(&link, &mut web, download)?,
        };
        let referer = if site == "rtbf.be" {
            join(&link.url, "https://www.rtbf.be/")?
        } else {
            web.last_url().cloned().unwrap_or_else(|| link.url.clone())
        };
        let direct = site == "wallhaven.cc" && link.url.path().starts_with("/full/");
        let probe = direct
            || site == "rtbf.be"
            || (!download
                && matches!(
                    site,
                    "javhd.com"
                        | "cracked.com"
                        | "imgsrc.ru"
                        | "thotporn.tv"
                        | "yuvutu.com"
                        | "otaku-attitude.net"
                ));
        let media = if download || probe {
            item.media
                .map(|raw| {
                    let mut target = join(&referer, &decode(&raw))?;
                    if target.scheme() == "http" {
                        target.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
                    }
                    media_url(site, target)
                })
                .transpose()?
        } else {
            None
        };
        if download && media.is_none() {
            return Err(Error::Protocol);
        }
        let resumable = !matches!(
            site,
            "cracked.com" | "wallhaven.cc" | "swiftload.io" | "gettr.com"
        );
        let max_chunks = match site {
            "empflix.com" => 2,
            "c-span.org" | "drtuber.com" | "dbree.org" | "rtbf.be" | "yuvutu.com" => MAX_CHUNKS,
            _ => 1,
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
        if probe && let Some(url) = &file.media {
            match file.probe_size(&net, url) {
                Ok(length) => file.info.size = length.or(file.info.size),
                Err(Error::NotFound | Error::Protocol | Error::Restricted) if direct => {
                    let fallback = Url::parse(&format!("https://wallhaven.cc/w/{}", link.fid))
                        .map_err(|_| Error::InvalidUrl)?;
                    let mut result = Self::inspect(&fallback, cancel, download)?;
                    result.info.canonical = link.url.into();
                    return Ok(result);
                }
                Err(e) => return Err(e),
            }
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
        let url = self
            .media
            .as_ref()
            .ok_or_else(|| io::Error::other(Error::Protocol))?;
        self.request(api, headers, url).map_err(io::Error::other)
    }
    fn request(&self, api: &dyn Api, headers: &HeaderMap, start: &Url) -> Result<Response, Error> {
        let mut target = start.clone();
        let mut jar = self.cookies.clone();
        let mut post = self.info.site == "lulacloud.com";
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
            let response = if post {
                api.post(&url, &request, String::new(), jar.header_for(&url))
            } else {
                api.get(&url, &request, jar.header_for(&url))
            }
            .map_err(|_| Error::Network)?;
            jar.absorb(&url, response.headers());
            if let Some(s) = crate::retry::response_delay(&response) {
                return Err(delay(s));
            }
            if let Some(next) = hostweb::redirect(response.status(), response.headers(), &url) {
                post &= matches!(response.status().as_u16(), 307 | 308);
                target = next?;
                if self.info.site == "otaku-attitude.net" && target.path() == "/erreur-404.html" {
                    return Err(Error::NotFound);
                }
                continue;
            }
            match (self.info.site, response.status().as_u16()) {
                ("otaku-attitude.net", 403) => return Err(delay(300)),
                ("wallhaven.cc", 429) => return Err(delay(30)),
                ("rtbf.be", 603) => return Err(Error::Restricted),
                (
                    "javhd.com" | "drtuber.com" | "c-span.org" | "dbree.org" | "thotporn.tv",
                    403 | 404,
                ) => return Err(delay(3600)),
                _ => (),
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
