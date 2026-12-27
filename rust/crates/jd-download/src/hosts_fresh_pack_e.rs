mod api;
mod chip;
mod forms;
mod links;
mod pages;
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
use serde_json::{Value, json};
use std::io;

pub const LOOPBACK_VAR: &str = "JD_HOSTS_FRESH_PACK_E_LOOPBACK_PORT";
pub const MAX_CHUNKS: usize = crate::providers::DIRECT_MAX_CHUNKS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Invalid host response or URL")]
    Invalid,
    #[error("File not found")]
    Missing,
    #[error("Private file")]
    Private,
    #[error("Account required")]
    Account,
    #[error("Password required")]
    Password,
    #[error("Rate limited for {0} seconds")]
    RateLimited(u64),
    #[error("Browser verification required")]
    Captcha,
    #[error("Request failed")]
    Request,
    #[error("Temporarily unavailable for {0} seconds")]
    Unavailable(u64),
    #[error("Cancelled")]
    Cancelled,
    #[error("Unsupported download method")]
    Unsupported,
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
pub struct File {
    info: Info,
    id: String,
    host: &'static str,
    media: Url,
    referer: Url,
    cookies: CookieJar,
    cancel: CancelToken,
    resume: bool,
    chunks: usize,
}

struct Item {
    name: String,
    size: Option<u64>,
    media: Option<Url>,
    id: Option<String>,
    resume: bool,
    chunks: usize,
    referer: Option<Url>,
}

impl Item {
    fn new(name: &str, size: Option<u64>) -> Self {
        Self {
            name: name.to_owned(),
            size,
            media: None,
            id: None,
            resume: true,
            chunks: 1,
            referer: None,
        }
    }
    fn direct(&mut self, base: &Url, raw: &str) -> Result<(), Error> {
        self.media = Some(join(base, raw)?);
        Ok(())
    }
}

fn join(base: &Url, raw: &str) -> Result<Url, Error> {
    if raw.trim().is_empty() {
        return Err(Error::Invalid);
    }
    base.join(&decode(raw.trim())).map_err(|_| Error::Invalid)
}

fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}
fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str, Error> {
    v[k].as_str()
        .filter(|s| !s.is_empty())
        .ok_or(Error::Invalid)
}
fn wait(web: &Web<'_>, seconds: u64) -> Result<(), Error> {
    if seconds > 120 {
        return Err(Error::Unavailable(seconds));
    }
    Ok(web.pause(seconds)?)
}
fn scope() -> Scope {
    Scope {
        label: "FreshPackE",
        loopback_var: LOOPBACK_VAR,
        media: |h| {
            ALL_DOMAINS
                .iter()
                .any(|d| links::pages(d)(h) || links::allowed(d, h))
                || links::allowed("filemoon.sx", h)
        },
        plain_media: false,
    }
}

fn validate(page: Page) -> Result<Page, Error> {
    let challenge = rx!(
        r"cf-chl-|cf-turnstile|turnstile-form|challenge-platform|h-captcha|g-recaptcha|frc-captcha"
    );
    if challenge.is_match(&page.body) {
        return Err(Error::Captcha);
    }
    match page.status {
        404 | 410 => Err(Error::Missing),
        400 if page.url.host_str() == Some("api.filecat.net")
            && page.url.path().starts_with("/file/") =>
        {
            Err(Error::Missing)
        }
        401 => Err(Error::Account),
        403 => Err(Error::Private),
        429 => Err(Error::RateLimited(300)),
        500..=599 => Err(Error::Unavailable(300)),
        200..=299 => Ok(page),
        _ => Err(Error::Request),
    }
}

fn get(web: &mut Web<'_>, url: &Url) -> Result<Page, Error> {
    validate(web.page(Method::Get, url)?)
}
fn json_page(page: Page) -> Result<Value, Error> {
    serde_json::from_str(&validate(page)?.body).map_err(|_| Error::Invalid)
}
fn post_json(
    web: &mut Web<'_>,
    url: &Url,
    data: &Value,
    mut headers: HeaderMap,
) -> Result<Value, Error> {
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    json_page(web.page_with_headers(Method::Post(data.to_string()), url, &headers)?)
}

fn xhr() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    headers.insert(
        header::ACCEPT,
        HeaderValue::from_static("application/json, text/javascript, */*; q=0.01"),
    );
    headers
}

fn inspect(
    api: &dyn Api,
    url: &Url,
    cancel: &CancelToken,
    download: bool,
) -> Result<(Item, CookieJar, Link), Error> {
    let link = links::parse(url).ok_or(Error::Invalid)?;
    let mut web = Session::new(api, Some(cancel), links::pages(link.host));
    web.check()?;
    let mut item = match link.host {
        "filemoon.sx" | "xtremestream.co" | "playhydrax.com" | "cumcams.cc" | "porncide.online" => {
            video::read(&link, &mut web, download)?
        }
        "filecat.net" => api::cat(&link, &mut web, download)?,
        "datoid.cz" | "pornoid.cz" => api::datoid(&link, &mut web, download)?,
        "anonfilesnew.com" | "filefa.st" => api::anon(&link, &mut web, download)?,
        "filesmonster.com" => forms::monster(&link, &mut web, download)?,
        "fshare.vn" => forms::share(&link, &mut web, download)?,
        "chip.de" | "chip.eu" => chip::read(&link, &mut web, download)?,
        _ => pages::read(&link, &mut web, download)?,
    };
    web.check()?;
    item.name = safe_component(&item.name).ok_or(Error::Invalid)?;
    if let Some(media) = &item.media {
        check_media(link.host, media)?;
    }
    Ok((item, web.cookies(), link))
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    let (item, _, _) = inspect(&Net::new(scope())?, url, cancel, false)?;
    Ok(Info {
        name: item.name,
        size: item.size,
        available: true,
    })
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
        Ok(Self {
            info: Info {
                name: item.name,
                size: item.size,
                available: true,
            },
            id: item.id.or_else(|| link_id(url)).ok_or(Error::Invalid)?,
            host: link.host,
            media: item.media.ok_or(Error::Invalid)?,
            referer: item.referer.unwrap_or(link.url),
            resume: item.resume,
            chunks: item.chunks,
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
        requested.clamp(1, self.chunks)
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
            return media_response(self.host, response);
        }
        Err(Error::Invalid)
    }
}

fn media_response(host: &str, response: Response) -> Result<Response, Error> {
    match response.status().as_u16() {
        403 | 404 if matches!(host, "photos.google.com" | "filecat.net") => {
            return Err(Error::Unavailable(3600));
        }
        403 | 404 if matches!(host, "chip.de" | "vimm.net") => return Err(Error::Unavailable(300)),
        404 | 410 => return Err(Error::Missing),
        401 | 403 => return Err(Error::Private),
        429 => return Err(Error::RateLimited(300)),
        503 => return Err(Error::Unavailable(300)),
        416 => return Ok(response),
        200 | 206 => (),
        _ => return Err(Error::Request),
    }
    let mime = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if mime.contains("mpegurl") {
        return Err(Error::Unsupported);
    }
    if mime.contains("html")
        || mime.contains("xml")
        || mime.contains("json")
        || mime.starts_with("text/")
    {
        let b = hostweb::read_text(response)?;
        if b.contains("/download/cancel.php") {
            return Err(Error::RateLimited(60));
        }
        if b.contains("Tài nguyên bạn yêu cầu không tìm thấy") {
            return Err(Error::Unavailable(600));
        }
        return Err(Error::Invalid);
    }
    if response.status() == 200 && (mime.is_empty() || mime.contains("octet-stream")) {
        use std::io::Read;
        let (parts, mut body) = response.into_parts();
        let mut prefix = Vec::new();
        body.by_ref()
            .take(512)
            .read_to_end(&mut prefix)
            .map_err(|_| Error::Request)?;
        if rx!(r"^\s*(?:\x{feff})?\s*<(?:!doctype\s+html|html|head|body)\b")
            .is_match(&String::from_utf8_lossy(&prefix))
        {
            return Err(Error::Invalid);
        }
        return Ok(http::Response::from_parts(
            parts,
            Box::new(io::Cursor::new(prefix).chain(body)),
        ));
    }
    Ok(response)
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
    if url.path().ends_with("/not_found.gif") {
        return Err(Error::Missing);
    }
    if url.path().to_ascii_lowercase().ends_with(".m3u8") {
        return Err(Error::Unsupported);
    }
    Ok(())
}
