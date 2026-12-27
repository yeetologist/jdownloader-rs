mod links;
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

pub const LOOPBACK_VAR: &str = "JD_HOSTS_WAVE7_F_ALLOW_LOOPBACK";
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
        label: "Wave 7 F",
        loopback_var: LOOPBACK_VAR,
        media: |h| ALL_DOMAINS.iter().any(|s| allowed(s, h)),
        plain_media: false,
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
    pub md5: Option<String>,
    pub id: String,
    pub canonical: String,
    pub site: &'static str,
    pub name: String,
    pub size: Option<u64>,
    pub resumable: bool,
    pub max_chunks: usize,
}
#[derive(Clone)]
pub struct File {
    info: Info,
    media: Url,
    referer: Url,
    cookies: CookieJar,
    cancel: CancelToken,
}

struct Visit<'a> {
    api: &'a dyn Api,
    cancel: &'a CancelToken,
    link: Link,
    info: Info,
    download: bool,
    cookies: CookieJar,
}

fn status(r: &Response, site: &str) -> Result<(), Error> {
    if let Some(s) = crate::retry::response_delay(r) {
        return Err(wait(s));
    }
    match r.status().as_u16() {
        200..=399 => Ok(()),
        404 | 410 => Err(Error::NotFound),
        401 => Err(Error::AccountRequired),
        403 | 451 => Err(Error::Restricted),
        400 if site == "sharegadget.com" => Err(Error::NotFound),
        503 | 509 => Err(wait(300)),
        429 => Err(Error::RateLimited(None)),
        _ => Err(Error::Protocol),
    }
}

impl Visit<'_> {
    fn page(&mut self, mut url: Url) -> Result<(Url, String), Error> {
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            validate(self.link.site, &url)?;
            let mut h = HeaderMap::new();
            if url.origin() == self.link.url.origin() && url != self.link.url {
                h.insert(header::REFERER, header_value(self.link.url.as_str())?);
            }
            let r = self
                .api
                .get(&url, &h, self.cookies.header_for(&url))
                .map_err(|_| Error::Network)?;
            self.cookies.absorb(&url, r.headers());
            if self.link.site == "126disk.com" {
                match (url.path(), r.status().as_u16()) {
                    ("/download.php", 404) => return Err(Error::RateLimited(None)),
                    (_, 403) => return Err(Error::NotFound),
                    _ => {}
                }
            }
            status(&r, self.link.site)?;
            if let Some(next) = hostweb::redirect(r.status(), r.headers(), &url) {
                url = next?;
                if self.link.site == "123video.nl" && !is_file(url.as_str())
                    || self.link.site == "snotr.com"
                        && !url.host_str().is_some_and(|h| on_domain(h, "snotr.com"))
                {
                    return Err(Error::NotFound);
                }
                continue;
            }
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
    pub fn karelia_part(url: &Url, name: &str, cancel: &CancelToken) -> Result<Self, Error> {
        Self::inspect(&Net::new(scope())?, url, cancel, true, Some(name))
    }
    fn inspect(
        api: &dyn Api,
        url: &Url,
        cancel: &CancelToken,
        download: bool,
        part: Option<&str>,
    ) -> Result<Self, Error> {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let link = links::parse(url.as_str())?;
        let site = link.site;
        if part.is_some() && site != "file.karelia.ru" {
            return Err(Error::InvalidUrl);
        }
        let resumable = !matches!(
            site,
            "file.karelia.ru"
                | "googlegroups.com"
                | "amunet.cloud"
                | "126disk.com"
                | "tenfiles.com"
                | "directimages.photobucket.com"
        );
        let info = Info {
            id: link.key.clone(),
            canonical: link.url.to_string(),
            site,
            name: link.fid.clone(),
            size: None,
            md5: None,
            resumable,
            max_chunks: if !resumable || matches!(site, "sharegadget.com" | "xkcd.com") {
                1
            } else {
                MAX_CHUNKS
            },
        };
        let mut v = Visit {
            api,
            cancel,
            link,
            info,
            download,
            cookies: CookieJar::default(),
        };
        let target = v.extract(part)?;
        v.info.name = safe_component(&decode(&v.info.name)).ok_or(Error::Protocol)?;
        let probe = target.is_some()
            && matches!(
                site,
                "mojevideo.sk"
                    | "gaytube.com"
                    | "vporno.tv"
                    | "123video.nl"
                    | "vitaminogretmen.com"
                    | "directimages.photobucket.com"
                    | "xkcd.com"
            );
        let media = match target {
            Some(u) => u,
            None if !download => v.link.url.clone(),
            None => return Err(Error::Protocol),
        };
        validate(site, &media)?;
        let mut file = Self {
            info: v.info,
            media,
            referer: v.link.url,
            cookies: v.cookies,
            cancel: cancel.clone(),
        };
        if probe {
            let response = file.download(api, &HeaderMap::new())?;
            file.info.size = length(&response);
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
        self.open_range(client, headers).map_err(io::Error::other)
    }
    pub fn open_range(&self, client: &Client, headers: &HeaderMap) -> Result<Response, Error> {
        let net = Net::with_client(client.clone(), scope());
        if self.info.site == "trailers.apple.com" {
            self.download(&Apple { client, net }, headers)
        } else {
            self.download(&net, headers)
        }
    }
    #[must_use]
    pub fn info(&self) -> &Info {
        &self.info
    }

    fn download(&self, api: &dyn Api, headers: &HeaderMap) -> Result<Response, Error> {
        let mut url = self.media.clone();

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
            let r = api
                .get(&url, &h, jar.header_for(&url))
                .map_err(|_| Error::Network)?;
            jar.absorb(&url, r.headers());
            if r.status().as_u16() == 416 {
                return Ok(r);
            }
            match (self.info.site, r.status().as_u16()) {
                ("global-files.net", 403 | 404) => return Err(wait(3600)),
                ("directimages.photobucket.com", 403) => return Err(Error::RateLimited(None)),
                _ => status(&r, self.info.site)?,
            }
            if let Some(next) = hostweb::redirect(r.status(), r.headers(), &url) {
                url = next?;
                continue;
            }
            if r.headers()
                .get(header::CONTENT_TYPE)
                .and_then(|h| h.to_str().ok())
                .is_some_and(|s| {
                    s.to_ascii_lowercase().contains("html")
                        || self.info.site == "trailers.apple.com" && s.starts_with("text/")
                })
            {
                let body = hostweb::read_text(r)?;
                pages::errors(self.info.site, &body)?;
                match self.info.site {
                    "trailers.apple.com" => {
                        let mov = first(rx!(r#"((?:https?://)[^\s<>"']+?\.mov)"#), &body)
                            .or_else(|| first(rx!(r"!([^\s!]+?\.mov)"), &body))
                            .ok_or(Error::Protocol)?;
                        url = join(&url, mov)?;
                        continue;
                    }
                    "mojevideo.sk"
                    | "gaytube.com"
                    | "vporno.tv"
                    | "amunet.cloud"
                    | "123video.nl"
                    | "vitaminogretmen.com"
                    | "xkcd.com" => return Err(Error::NotFound),
                    _ => {}
                }
                return Err(Error::Protocol);
            }
            return checked(r);
        }
        Err(Error::Protocol)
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
pub fn open_range(file: &File, headers: &HeaderMap) -> Result<Response, Error> {
    file.open_range(&Client::new().map_err(|_| Error::Network)?, headers)
}
pub fn download(file: &File) -> Result<Response, Error> {
    open_range(file, &HeaderMap::new())
}
struct Apple<'a> {
    client: &'a Client,
    net: Net,
}
impl Api for Apple<'_> {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        validate("trailers.apple.com", url).map_err(io::Error::other)?;
        let mut h = headers.clone();
        let referer = h.remove(header::REFERER);
        let target = match std::env::var(LOOPBACK_VAR)
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|p| *p != 0)
        {
            Some(port) => format!(
                "http://127.0.0.1:{port}{}",
                &url[url::Position::BeforePath..]
            ),
            None => url.to_string(),
        };
        self.client.get_with_headers(
            &target,
            &h,
            cookie,
            referer.as_ref().and_then(|v| v.to_str().ok()),
            Some("QuickTime/7.2 (qtver=7.2;os=Windows NT 5.1Service Pack 3)"),
        )
    }
    fn post(
        &self,
        url: &Url,
        h: &HeaderMap,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        self.net.post(url, h, body, cookie)
    }
}
