mod links;
mod media;
mod pages;
#[cfg(test)]
mod tests;
use crate::{
    hostweb::{
        self, Api, CookieJar, Fault, Net, Scope,
        text::{decode, first, rx, safe_component, size},
    },
    probe::Response,
    providers::on_domain,
    transport::Client,
};
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
pub use links::{ALL_DOMAINS, canonical, is_file, link_id, site_host};
use links::{Link, allowed};
use reqwest::Url;

use std::{
    io::{self, Read},
    time::Duration,
};

pub const LOOPBACK_VAR: &str = "JD_HOSTS_WAVE8_C_ALLOW_LOOPBACK";
pub const MAX_CHUNKS: usize = crate::providers::DIRECT_MAX_CHUNKS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Invalid host URL")]
    InvalidUrl,
    #[error("File not found")]
    NotFound,
    #[error("Access restricted")]
    Restricted,
    #[error("Captcha required")]
    CaptchaRequired,
    #[error("Account required")]
    AccountRequired,
    #[error("Rate limited ({0:?})")]
    RateLimited(Option<Duration>),
    #[error("Unsupported stream")]
    Unsupported,
    #[error("Cancelled")]
    Cancelled,
    #[error("Network request failed")]
    Network,
    #[error("Unexpected host response")]
    Protocol,
    #[error("I/O error")]
    Io,
}

impl From<Fault> for Error {
    fn from(f: Fault) -> Self {
        match f {
            Fault::Invalid => Self::Protocol,
            Fault::Cancelled => Self::Cancelled,
            Fault::Request => Self::Network,
            Fault::Delayed(s) => wait(s),
        }
    }
}
fn wait(s: u64) -> Error {
    Error::RateLimited(Some(Duration::from_secs(s)))
}
fn scope() -> Scope {
    Scope {
        label: "Wave 8 C",
        loopback_var: LOOPBACK_VAR,
        media: |h| ALL_DOMAINS.iter().any(|s| allowed(s, h)),
        plain_media: false,
    }
}
fn pace(site: &'static str, cancel: &CancelToken) -> Result<(), Error> {
    use std::{collections::BTreeMap, sync::Mutex, time::Instant};
    static LAST: Mutex<BTreeMap<&str, Instant>> = Mutex::new(BTreeMap::new());
    if !links::is_fembed(site)
        || std::env::var(LOOPBACK_VAR)
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .is_some_and(|port| port != 0)
    {
        return Ok(());
    }
    loop {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let mut last = LAST.lock().map_err(|_| Error::Protocol)?;
        let remaining = last.get(site).map_or(Duration::ZERO, |t| {
            Duration::from_secs(8).saturating_sub(t.elapsed())
        });
        if remaining.is_zero() {
            last.insert(site, Instant::now());
            return Ok(());
        }
        drop(last);
        std::thread::sleep(remaining.min(Duration::from_millis(250)));
    }
}
fn validate(site: &str, url: &Url) -> Result<(), Error> {
    if url.scheme() != "https"
        || url.port().is_some()
        || url.password().is_some()
        || !url.username().is_empty()
        || !url.host_str().is_some_and(|h| allowed(site, h))
    {
        return Err(Error::InvalidUrl);
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub id: String,
    pub canonical: String,
    pub site: &'static str,
    pub name: String,
    pub size: Option<u64>,
    pub md5: Option<String>,
    pub resumable: bool,
    pub max_chunks: usize,
}
#[derive(Clone)]
pub struct File {
    info: Info,
    media: Url,
    referer: Url,
    cookies: CookieJar,
    post: Option<String>,
    cancel: CancelToken,
}

struct Visit<'a> {
    api: &'a dyn Api,
    cancel: &'a CancelToken,
    link: Link,
    referer: Url,
    info: Info,
    download: bool,
    cookies: CookieJar,
    post: Option<String>,
}

fn status(r: &Response) -> Result<(), Error> {
    if let Some(s) = crate::retry::response_delay(r) {
        return Err(wait(s));
    }
    match r.status().as_u16() {
        200..=399 => Ok(()),
        404 | 410 => Err(Error::NotFound),
        401 => Err(Error::AccountRequired),
        403 | 451 => Err(Error::Restricted),
        503 | 509 => Err(wait(300)),
        429 => Err(Error::RateLimited(None)),
        _ => Err(Error::Protocol),
    }
}

impl Visit<'_> {
    fn request(
        &mut self,
        url: &Url,
        body: Option<String>,
        mut h: HeaderMap,
    ) -> Result<Response, Error> {
        if self.cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        validate(self.link.site, url)?;
        pace(self.link.site, self.cancel)?;
        let cookies = self.cookies.header_for(url);

        if url.origin() == self.referer.origin() && (*url != self.referer || body.is_some()) {
            h.insert(
                header::REFERER,
                header_value(&self.referer[..url::Position::AfterQuery])?,
            );
        }
        let r = match body {
            Some(b) => self.api.post(url, &h, b, cookies),
            None => self.api.get(url, &h, cookies),
        }
        .map_err(|_| Error::Network)?;
        self.cookies.absorb(url, r.headers());
        if self.link.site != "my-files.su" || r.status().as_u16() != 500 {
            status(&r)?;
        }
        Ok(r)
    }
    fn page(&mut self, url: Url) -> Result<(Url, String), Error> {
        self.submit(url, None)
    }
    fn submit(&mut self, mut url: Url, mut body: Option<String>) -> Result<(Url, String), Error> {
        for _ in 0..=5 {
            let r = self.request(&url, body.clone(), HeaderMap::new())?;
            if let Some(next) = hostweb::redirect(r.status(), r.headers(), &url) {
                let next = join(&url, next?.as_str())?;
                if !matches!(r.status().as_u16(), 307 | 308) {
                    body = None;
                }
                if body.is_some() && next.origin() != url.origin() {
                    return Err(Error::InvalidUrl);
                }
                url = next;
                continue;
            }
            self.referer = url.clone();
            let html = hostweb::read_text(r)?;
            pages::errors(self.link.site, &html)?;
            return Ok((url, html));
        }
        Err(Error::Protocol)
    }
}
fn join(base: &Url, path: &str) -> Result<Url, Error> {
    let mut url = base
        .join(&decode(path).replace(r"\/", "/"))
        .map_err(|_| Error::InvalidUrl)?;
    if url.scheme() == "http" {
        url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    }
    Ok(url)
}
fn header_value(s: &str) -> Result<HeaderValue, Error> {
    HeaderValue::from_str(s).map_err(|_| Error::Protocol)
}
pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    File::check(url, cancel)
}
struct Gloria<'a> {
    main: &'a Url,
    direct: &'a Url,
    name: &'a str,
    size: Option<u64>,
}
impl File {
    pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
        Self::inspect(&Net::new(scope())?, url, cancel, false, None).map(|f| f.info)
    }
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::open(&Net::new(scope())?, url, cancel)
    }
    pub(crate) fn open(api: &dyn Api, url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::inspect(api, url, cancel, true, None)
    }
    pub fn gloria(
        url: &Url,
        main: &Url,
        direct: &Url,
        name: &str,
        size: Option<u64>,
        cancel: &CancelToken,
    ) -> Result<Self, Error> {
        let link = links::parse(url.as_str())?;
        if link.site != "gloria.tv" {
            return Err(Error::InvalidUrl);
        }
        validate(link.site, main)?;
        validate(link.site, direct)?;
        Self::inspect(
            &Net::new(scope())?,
            url,
            cancel,
            true,
            Some(Gloria {
                main,
                direct,
                name,
                size,
            }),
        )
    }
    fn inspect(
        api: &dyn Api,
        url: &Url,
        cancel: &CancelToken,
        download: bool,
        context: Option<Gloria<'_>>,
    ) -> Result<Self, Error> {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let link = links::parse(url.as_str())?;
        let site = link.site;
        let info = Info {
            id: link.key.clone(),
            canonical: link.url.to_string(),
            site,
            name: link.fid.clone(),
            size: None,
            md5: None,
            resumable: true,
            max_chunks: match site {
                "filehorst.de" | "5mod-file.ru" | "webmshare.com" | "xpornium.net" => 1,
                "espafiles.com" => 2,
                "my-files.su" => 10,
                _ if links::is_fembed(site) => 1,
                _ => MAX_CHUNKS,
            },
        };
        let mut v = Visit {
            api,
            cancel,
            referer: link.url.clone(),
            link,
            info,
            download,
            cookies: CookieJar::default(),
            post: None,
        };
        let target = if let Some(g) = context {
            v.referer = g.main.clone();
            v.page(g.main.clone())?;
            g.name.clone_into(&mut v.info.name);
            v.info.size = g.size;
            Some(g.direct.clone())
        } else {
            v.extract()?
        };
        v.info.name = safe_component(&decode(&v.info.name)).ok_or(Error::Protocol)?;
        let referer = v.referer;
        let media = match target {
            Some(u) => u,
            None if !download => v.link.url.clone(),
            None => return Err(Error::Protocol),
        };
        validate(site, &media)?;
        let mut file = Self {
            post: v.post,
            info: v.info,
            media,
            referer,
            cookies: v.cookies,
            cancel: cancel.clone(),
        };
        let probe = matches!(
            site,
            "moviefap.com" | "poopeegirls.com" | "fuqer.com" | "webmshare.com" | "ancensored.com"
        ) || (!download
            && (matches!(site, "pornziz.com" | "xnhub.com") || links::is_fembed(site)));
        if probe && file.media != v.link.url {
            file.probe(api, download)?;
        }
        Ok(file)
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
    #[must_use]
    pub fn id(&self) -> String {
        self.info.id.clone()
    }
    pub fn get(&self, client: &Client, headers: &HeaderMap) -> io::Result<Response> {
        self.fetch(&Net::with_client(client.clone(), scope()), headers)
    }
    pub(crate) fn fetch(&self, api: &dyn Api, headers: &HeaderMap) -> io::Result<Response> {
        self.download(api, headers).map_err(io::Error::other)
    }
    fn download(&self, api: &dyn Api, headers: &HeaderMap) -> Result<Response, Error> {
        let mut url = self.media.clone();
        let mut post = self.post.as_ref();

        let mut jar = self.cookies.clone();
        let mut h = HeaderMap::new();
        if self.resumable() {
            for key in [header::RANGE, header::IF_RANGE] {
                if let Some(value) = headers.get(&key) {
                    h.insert(key, value.clone());
                }
            }
        }

        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            validate(self.info.site, &url)?;
            let referer = if self.referer.origin() == url.origin() {
                &self.referer[..url::Position::AfterQuery]
            } else {
                &self.referer[..url::Position::BeforePath]
            };
            h.insert(header::REFERER, header_value(referer)?);
            if rx!(r"\.(m3u8|mpd|f4m?)$").is_match(url.path()) {
                return Err(Error::Unsupported);
            }
            pace(self.info.site, &self.cancel)?;
            let cookies = jar.header_for(&url);
            let r = match post {
                Some(b) => api.post(&url, &h, b.clone(), cookies),
                None => api.get(&url, &h, cookies),
            }
            .map_err(|_| Error::Network)?;
            jar.absorb(&url, r.headers());
            if r.status().as_u16() == 416 {
                return Ok(r);
            }
            media_status(self.info.site, &r)?;
            if let Some(next) = hostweb::redirect(r.status(), r.headers(), &url) {
                let next = join(&url, next?.as_str())?;
                if !matches!(r.status().as_u16(), 307 | 308) {
                    post = None;
                }
                if post.is_some() && next.origin() != url.origin() {
                    return Err(Error::InvalidUrl);
                }
                url = next;
                continue;
            }
            if r.headers()
                .get(header::CONTENT_TYPE)
                .and_then(|h| h.to_str().ok())
                .is_some_and(|s| s.to_ascii_lowercase().contains("html"))
            {
                pages::errors(self.info.site, &hostweb::read_text(r)?)?;
                return Err(Error::Protocol);
            }
            return checked(r);
        }
        Err(Error::Protocol)
    }
}
fn media_status(site: &str, r: &Response) -> Result<(), Error> {
    match (site, r.status().as_u16()) {
        ("freefuckvidz.com", 401) => Err(Error::RateLimited(None)),
        ("filehorst.de", 503) => Err(wait(180)),
        ("my-files.su", 403 | 404 | 500) | ("xpornium.net", 403 | 404) => Err(wait(300)),
        (
            "5mod-file.ru" | "poopeegirls.com" | "fuqer.com" | "webmshare.com" | "ancensored.com"
            | "espafiles.com" | "pornziz.com" | "xnhub.com",
            403 | 404,
        )
        | ("pornziz.com" | "xnhub.com", 408) => Err(wait(3600)),
        _ => status(r),
    }
}
impl File {
    fn probe(&mut self, api: &dyn Api, download: bool) -> Result<(), Error> {
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, HeaderValue::from_static("bytes=0-511"));
        match self.download(api, &headers) {
            Ok(r) if r.status().as_u16() == 416 => return Err(Error::Protocol),
            Ok(r) => self.info.size = length(&r),
            Err(e) if matches!(self.info.site, "pornziz.com" | "xnhub.com") => return Err(e),
            Err(
                Error::Protocol | Error::Restricted | Error::NotFound | Error::RateLimited(Some(_)),
            ) => match self.info.site {
                "poopeegirls.com" | "fuqer.com" if download => return Err(wait(600)),
                "poopeegirls.com" | "fuqer.com" => {}
                "webmshare.com" => return Err(Error::RateLimited(None)),
                _ => return Err(Error::NotFound),
            },
            Err(e) => return Err(e),
        }
        Ok(())
    }
}
fn checked(r: Response) -> Result<Response, Error> {
    let mime = r
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if mime.contains("mpegurl") || mime.contains("dash+xml") {
        return Err(Error::Unsupported);
    }
    if mime.contains("html") || mime.contains("json") || !matches!(r.status().as_u16(), 200 | 206) {
        return Err(Error::Protocol);
    }
    let (parts, mut body) = r.into_parts();
    let mut prefix = Vec::new();
    body.by_ref()
        .take(512)
        .read_to_end(&mut prefix)
        .map_err(|_| Error::Io)?;
    let start = String::from_utf8_lossy(&prefix);
    if rx!(r"^\s*(?:#EXTM3U|(?:<\?xml[^>]*>\s*)?<MPD\b)").is_match(&start) {
        return Err(Error::Unsupported);
    }
    if prefix.is_empty()
        || rx!(r"^\s*(?:<!doctype|<html|<head|<script|<body|<title)").is_match(&start)
    {
        return Err(Error::Protocol);
    }
    Ok(http::Response::from_parts(
        parts,
        Box::new(io::Cursor::new(prefix).chain(body)),
    ))
}

fn length(r: &Response) -> Option<u64> {
    if r.status().as_u16() == 206 {
        return r
            .headers()
            .get(header::CONTENT_RANGE)?
            .to_str()
            .ok()?
            .rsplit_once('/')?
            .1
            .parse()
            .ok();
    }
    r.headers()
        .get(header::CONTENT_LENGTH)?
        .to_str()
        .ok()?
        .parse()
        .ok()
}
pub use check as info;
pub fn open(url: &Url, cancel: &CancelToken) -> Result<File, Error> {
    File::resolve(url, cancel)
}
pub fn download(url: &Url, cancel: &CancelToken) -> Result<Response, Error> {
    open(url, cancel)?.download(&Net::new(scope())?, &HeaderMap::new())
}
pub fn open_range(file: &File, start: u64, end: u64) -> Result<Response, Error> {
    if end < start {
        return Err(Error::InvalidUrl);
    }
    let mut h = HeaderMap::new();
    h.insert(
        header::RANGE,
        header_value(&format!("bytes={start}-{end}"))?,
    );
    file.download(&Net::new(scope())?, &h)
}
impl File {
    #[must_use]
    pub fn info(&self) -> &Info {
        &self.info
    }
}
