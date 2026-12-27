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

pub const LOOPBACK_VAR: &str = "JD_HOSTS_WAVE8_E_ALLOW_LOOPBACK";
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
        label: "Wave 8 E",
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
        401 if site == "dl.free.fr" => Err(Error::Restricted),
        401 => Err(Error::AccountRequired),
        403 | 451 => Err(Error::Restricted),
        503 if site == "dl.free.fr" => Err(Error::NotFound),
        503 | 509 => Err(wait(300)),
        429 => Err(Error::RateLimited(None)),
        _ => Err(Error::Protocol),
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
        Self::inspect(&Net::new(scope())?, url, cancel, false).map(|f| f.info)
    }
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::open(&Net::new(scope())?, url, cancel)
    }
    pub(crate) fn open(api: &dyn Api, url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::inspect(api, url, cancel, true)
    }
    fn inspect(
        api: &dyn Api,
        url: &Url,
        cancel: &CancelToken,
        download: bool,
    ) -> Result<Self, Error> {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let link = links::parse(url.as_str())?;
        let site = link.site;
        let resumable = !matches!(
            site,
            "wunschgutschein.de"
                | "wunschgutschein.at"
                | "groovesharing.com"
                | "xyou.com"
                | "load.to"
                | "dufile.com"
        );
        let one = !resumable
            || matches!(
                site,
                "2bay.org" | "byt.su" | "fil.su" | "dl.free.fr" | "iceporn.com" | "viptube.com"
            );
        let info = Info {
            id: link.key.clone(),
            canonical: link.url.to_string(),
            site,
            name: link.fid.clone(),
            size: None,
            md5: None,
            resumable,
            max_chunks: if one { 1 } else { MAX_CHUNKS },
        };
        let mut visit = Visit {
            api,
            cancel,
            link,
            info,
            download,
            cookies: CookieJar::default(),
        };
        let target = visit.extract()?;
        let media = match target {
            Some(u) => u,
            None if !download => visit.link.url.clone(),
            None => return Err(Error::Protocol),
        };
        validate(site, &media)?;
        visit.info.name = safe_component(&decode(&visit.info.name)).ok_or(Error::Protocol)?;
        Ok(Self {
            info: visit.info,
            media,
            referer: visit.link.url,
            cookies: visit.cookies,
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
        self.download(&net, headers)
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

        let mut post = self.info.site == "load.to";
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
            let cookie = jar.header_for(&url);
            let r = if post {
                api.post(&url, &h, String::new(), cookie)
            } else {
                api.get(&url, &h, cookie)
            }
            .map_err(|_| Error::Network)?;
            jar.absorb(&url, r.headers());
            let code = r.status().as_u16();
            if code == 416 {
                return Ok(r);
            }
            let site = self.info.site;
            if matches!(code, 403 | 404)
                && (links::SCRIPT.contains(&site)
                    || matches!(
                        site,
                        "2bay.org"
                            | "byt.su"
                            | "fil.su"
                            | "xyou.com"
                            | "livestream.com"
                            | "aventertainments.com"
                            | "imgs.aventertainments.com"
                    ))
            {
                return Err(wait(3600));
            }
            status(&r, site)?;
            if let Some(next) = hostweb::redirect(r.status(), r.headers(), &url) {
                post &= matches!(code, 307 | 308);
                url = next?;
                continue;
            }
            if mime(&r).contains("html") {
                pages::errors(site, &url, &hostweb::read_text(r)?)?;
                return Err(Error::Protocol);
            }
            if matches!(site, "load.to" | "dl.free.fr")
                && !r.headers().contains_key(header::CONTENT_DISPOSITION)
            {
                return Err(Error::Protocol);
            }
            return checked(r);
        }
        Err(Error::Protocol)
    }
}
fn mime(r: &Response) -> String {
    r.headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase()
}
fn checked(r: Response) -> Result<Response, Error> {
    let mime = mime(&r);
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
