mod api;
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
use std::{io, time::Duration};
pub const LOOPBACK_VAR: &str = "JD_HOSTS_WAVE7_C_ALLOW_LOOPBACK";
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
const fn delay(seconds: u64) -> Error {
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
    mirrors: Vec<String>,
    post: Option<String>,
}
impl Item {
    fn new(name: impl Into<String>, size: Option<u64>, media: Option<&str>) -> Self {
        Self {
            name: name.into(),
            size,
            post: None,
            mirrors: Vec::new(),
            media: media.filter(|v| !v.trim().is_empty()).map(String::from),
        }
    }
}
fn scope(site: &str) -> Scope {
    Scope {
        label: "Wave 7C",
        loopback_var: LOOPBACK_VAR,
        media: links::pages(site),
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

    if page.status == 503
        && page
            .url
            .host_str()
            .is_some_and(|h| on_domain(h, "solidfiles.com"))
    {
        return Err(delay(28800));
    }
    status(page.status)?;
    errors(&page.body)?;
    Ok(page)
}
fn errors(body: &str) -> Result<(), Error> {
    if rx!(r"premium.only|only for premium users|account required|login required|Pentru a putea downloada va rugam sa va autentificati").is_match(body) {
        return Err(Error::AccountRequired);
    }
    if rx!(r"not available in your country|geo.blocked|requires (?:a )?password|enter password to continue|In this country site zaycev\.net is not|DRM protected").is_match(body) {
        return Err(Error::Restricted);
    }
    if rx!(r"file not found!|Acest fisier nu exista|Sorry, the file or folder does not exist|>Not Found<|FileIM - Not Found|>404<|We couldn't find the file you requested|Access to this file was disabled|The file you are trying to download has|>File not available|This file/folder has been disabled|Данная композиция заблокирована|文件不存在或已删除|Download URL is incorrect|>\s*0 vostfr streaming\s*<").is_match(body) {
        return Err(Error::NotFound);
    }
    if rx!(r"\[\d+\]：").is_match(body) {
        return Err(Error::RateLimited(None));
    }
    if rx!(r"Servers Maintenance").is_match(body) {
        return Err(delay(10800));
    }
    if rx!(r"Another Download Is Progressing|currently processing this file|preparing your download|only allowed to download one file").is_match(body) {
        return Err(delay(300));
    }
    if rx!(r"Another download is started").is_match(body) {
        return Err(delay(600));
    }
    if rx!(r"You exceeded your download (?:size limit|quota)|requested file is temporarily not available").is_match(body) {
        return Err(delay(3600));
    }
    Ok(())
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
fn filename(raw: &str) -> Option<String> {
    let mut name = safe_component(&raw.replace(['<', '>', ':', '"', '|', '?', '*'], "_"))?;
    if crate::publish::validate_name(&name) == Err(crate::publish::NameError::Reserved) {
        name.insert(0, '_');
    }
    crate::publish::validate_name(&name).ok()?;
    Some(name)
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
    media: Vec<Url>,
    post: Option<String>,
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
        let link = links::link(url)?;
        let site = link.site;
        let net = Net::new(scope(site))?;
        let mut web = Session::new(&net as &dyn Api, Some(cancel), links::pages(site));
        web.check()?;
        let item = pages::read(&link, &mut web, download)?;
        let referer = web.last_url().cloned().unwrap_or_else(|| link.url.clone());
        let probe =
            site == "video.mediaset.it" || site == "hidrive.com" && link.url.fragment().is_some();
        let media = if download || probe {
            item.media
                .into_iter()
                .chain(item.mirrors)
                .map(|raw| {
                    let mut target = join(&referer, &decode(&raw))?;
                    if target.scheme() == "http" {
                        target.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
                    }
                    media_url(site, target)
                })
                .collect::<Result<Vec<_>, _>>()?
        } else {
            Vec::new()
        };
        if download && media.is_empty() {
            return Err(Error::Protocol);
        }
        let resumable = matches!(
            site,
            "video.mediaset.it"
                | "solidfiles.com"
                | "docdroid.net"
                | "zaycev.net"
                | "wistia.com"
                | "hyperfileshare.com"
                | "anime-ultime.net"
        );
        let max_chunks = match site {
            "video.mediaset.it" | "zaycev.net" | "wistia.com" => MAX_CHUNKS,
            "docdroid.net" => 2,
            _ => 1,
        };
        let info = Info {
            id: link.id(),
            canonical: link.url.to_string(),
            site,
            name: filename(&item.name).ok_or(Error::Protocol)?,
            size: item.size,
            resumable,
            max_chunks,
        };
        let mut file = Self {
            info,
            media,
            post: item.post,
            cookies: web.cookies(),
            referer,
            cancel: cancel.clone(),
        };
        if probe && let Some(url) = file.media.first() {
            let mut headers = HeaderMap::new();
            headers.insert(header::RANGE, HeaderValue::from_static("bytes=0-0"));
            let response = file.request(&net, &headers, url)?;
            if site == "hidrive.com"
                && let Some(v) = response
                    .headers()
                    .get(header::CONTENT_DISPOSITION)
                    .and_then(|h| h.to_str().ok())
                && let Some(name) =
                    jd_form::disposition::filename(Some(v)).and_then(|s| filename(&s))
            {
                file.info.name = name;
            }
            file.info.size = Self::probe_size(&response)?;
            if download && site == "video.mediaset.it" && file.info.size.is_some_and(|n| n < 200) {
                return Err(delay(600));
            }
        }
        Ok(file)
    }
    fn probe_size(response: &Response) -> Result<Option<u64>, Error> {
        use crate::contentrange::{Decision, Request};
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
        self.fetch(
            &Net::with_client(client.clone(), scope(self.info.site)),
            headers,
        )
    }
    pub(crate) fn fetch(&self, api: &dyn Api, headers: &HeaderMap) -> io::Result<Response> {
        let mut last = Error::Protocol;
        for url in &self.media {
            match self.request(api, headers, url) {
                Err(e @ (Error::Network | Error::Protocol | Error::RateLimited(_))) => last = e,
                result => return result.map_err(io::Error::other),
            }
        }
        Err(io::Error::other(last))
    }
    fn request(&self, api: &dyn Api, headers: &HeaderMap, start: &Url) -> Result<Response, Error> {
        let mut target = start.clone();
        let mut jar = self.cookies.clone();
        let mut post = self.post.as_ref();
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            let url = media_url(self.info.site, target)?;
            if self.info.site == "iycdn.com" && url.path().ends_with("/503.html") {
                return Err(delay(300));
            }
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
            let response = if let Some(body) = post {
                api.post(&url, &request, body.clone(), jar.header_for(&url))
            } else {
                api.get(&url, &request, jar.header_for(&url))
            }
            .map_err(|_| Error::Network)?;
            jar.absorb(&url, response.headers());
            if let Some(s) = crate::retry::response_delay(&response) {
                return Err(delay(s));
            }
            if let Some(next) = hostweb::redirect(response.status(), response.headers(), &url) {
                target = next?;
                if !matches!(response.status().as_u16(), 307 | 308) {
                    post = None;
                } else if post.is_some() && target.origin() != url.origin() {
                    return Err(Error::InvalidUrl);
                }
                continue;
            }
            match (self.info.site, response.status().as_u16()) {
                ("hidrive.com" | "iycdn.com", 403 | 404) | ("iycdn.com", 503) => {
                    return Err(delay(300));
                }
                ("solidfiles.com", 503) => return Err(delay(600)),
                ("anime-ultime.net", 403) => return Err(delay(900)),
                ("anime-ultime.net", 503) => return Err(delay(60)),
                ("anime-ultime.net", 404)
                | (
                    "fileshare.ro"
                    | "download.gg"
                    | "commons.wikimedia.org"
                    | "docdroid.net"
                    | "wistia.com",
                    403 | 404,
                ) => return Err(delay(3600)),
                ("fileim.com", 200)
                    if response
                        .headers()
                        .get(header::CONTENT_LENGTH)
                        .is_some_and(|v| v == "0") =>
                {
                    return Err(delay(300));
                }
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
    if mime.contains("html") {
        let body = hostweb::read_text(response)?;
        errors(&body)?;
        if rx!(r"captcha|cf-chl-").is_match(&body) {
            return Err(Error::CaptchaRequired);
        }
        return Err(Error::Protocol);
    }
    let attachment = response
        .headers()
        .get(header::CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().starts_with("attachment"));
    if !matches!(code, 200 | 206)
        || mime.contains("json")
        || mime.contains("javascript")
        || (!attachment && (mime.is_empty() || mime.starts_with("text/")))
    {
        return Err(Error::Protocol);
    }
    Ok(response)
}
