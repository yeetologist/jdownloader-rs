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
use serde_json::Value;
use std::{io, time::Duration};

pub const LOOPBACK_VAR: &str = "JD_HOSTS_WAVE4_B_ALLOW_LOOPBACK";
pub const MAX_CHUNKS: usize = crate::providers::DIRECT_MAX_CHUNKS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Invalid file URL")]
    InvalidUrl,
    #[error("File not found")]
    NotFound,
    #[error("Access restricted")]
    Restricted,
    #[error("Captcha required")]
    CaptchaRequired,
    #[error("Account required")]
    AccountRequired,
    #[error("Temporarily unavailable, retry after {0:?}")]
    RateLimited(Option<Duration>),
    #[error("Unsupported media format")]
    Unsupported,
    #[error("Cancelled")]
    Cancelled,
    #[error("Network request failed")]
    Network,
    #[error("Unexpected host response")]
    Protocol,
    #[error("Transfer I/O failed")]
    Io,
}
impl From<Fault> for Error {
    fn from(f: Fault) -> Self {
        match f {
            Fault::Invalid => Self::Protocol,
            Fault::Request => Self::Network,
            Fault::Cancelled => Self::Cancelled,
            Fault::Delayed(s) => delay(s),
        }
    }
}

fn delay(s: u64) -> Error {
    Error::RateLimited(Some(Duration::from_secs(s)))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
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
    post: Option<String>,
    cancel: CancelToken,
}

#[derive(Default)]
struct Item {
    name: String,
    size: Option<u64>,
    direct: Option<String>,
    post: Option<String>,
    id: Option<String>,
}
type Web<'a> = Session<'a, dyn Api + 'a>;

fn scope() -> Scope {
    Scope {
        label: "Wave4B",
        loopback_var: LOOPBACK_VAR,
        media: |h| ALL_DOMAINS.iter().any(|site| links::media(site, h)),
        plain_media: false,
    }
}

fn join(base: &Url, raw: &str) -> Result<Url, Error> {
    if raw.trim().is_empty() {
        return Err(Error::Protocol);
    }
    base.join(&decode(raw).replace(r"\/", "/"))
        .map_err(|_| Error::Protocol)
}

fn validate(site: &str, url: &Url) -> Result<(), Error> {
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || !url.host_str().is_some_and(|h| links::media(site, h))
    {
        return Err(Error::Protocol);
    }
    if rx!(r"\.(m3u8|mpd)$").is_match(url.path()) {
        return Err(Error::Unsupported);
    }
    Ok(())
}

fn inspect(
    url: &Url,
    cancel: &CancelToken,
    download: bool,
    answer: Option<&str>,
) -> Result<(Info, Option<File>), Error> {
    let link = links::parse(url.as_str())?;
    let site = link.site;
    let api = Net::new(scope())?;
    let mut web = Session::new(&api as &dyn Api, Some(cancel), links::pages(site));
    let item = pages::inspect(&link, &mut web, download, answer)?;
    let referer = web.last_url().unwrap_or(&link.url).clone();
    let media = item
        .direct
        .as_deref()
        .map(|s| join(&referer, s))
        .transpose()?;
    if let Some(target) = &media {
        validate(site, target)?;
    }
    let info = Info {
        id: item.id.unwrap_or(link.id),
        canonical: link.url.into(),
        site,
        name: safe_component(&decode(&item.name)).ok_or(Error::Protocol)?,
        size: item.size,
        resumable: !matches!(site, "116pan.xyz" | "emload.com"),
        max_chunks: match site {
            "ok.ru" | "hog.tv" | "sexu.com" | "hotpic.cc" | "vids.myspace.com" | "upfiles.com" => {
                MAX_CHUNKS
            }
            s if links::is_cake(s) => MAX_CHUNKS,
            _ => 1,
        },
    };
    let file = media.map(|media| File {
        info: info.clone(),
        media,
        referer,
        cookies: web.cookies(),
        post: item.post,
        cancel: cancel.clone(),
    });
    Ok((info, file))
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    let (mut info, file) = inspect(url, cancel, false, None)?;
    if let Some(file) = file
        && info.size.is_none()
        && (matches!(
            info.site,
            "hotpic.cc"
                | "open3dlab.com"
                | "sfmlab.com"
                | "smutba.se"
                | "hog.tv"
                | "sexu.com"
                | "giphy.com"
        ) || links::is_cake(info.site))
    {
        let response = file.download(&Net::new(scope())?, &HeaderMap::new())?;
        info.size = response
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()?.parse().ok());
    }
    Ok(info)
}

impl File {
    pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
        check(url, cancel)
    }
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::open(url, cancel)
    }
    pub fn open(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        inspect(url, cancel, true, None)?.1.ok_or(Error::Protocol)
    }
    pub fn with_captcha(url: &Url, cancel: &CancelToken, answer: &str) -> Result<Self, Error> {
        inspect(url, cancel, true, Some(answer).filter(|a| !a.is_empty()))?
            .1
            .ok_or(Error::Protocol)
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
        self.download(api, headers).map_err(io::Error::other)
    }
    fn download(&self, api: &dyn Api, headers: &HeaderMap) -> Result<Response, Error> {
        let mut url = self.media.clone();
        let mut jar = self.cookies.clone();
        let mut post = self.post.as_ref();
        let site = self.info.site;
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            validate(site, &url)?;
            let mut request = headers.clone();
            request.remove(header::COOKIE);
            request.remove(header::AUTHORIZATION);
            let mut referer = self.referer.clone();
            if referer.origin() != url.origin() {
                referer.set_path("/");
                referer.set_query(None);
            }
            request.insert(
                header::REFERER,
                HeaderValue::from_str(referer.as_str()).map_err(|_| Error::Protocol)?,
            );
            let cookie = jar.header_for(&url);
            let response = if let Some(data) = post {
                api.post(&url, &request, data.clone(), cookie)
            } else {
                api.get(&url, &request, cookie)
            }
            .map_err(|_| Error::Network)?;
            jar.absorb(&url, response.headers());
            if let Some(wait) = crate::retry::response_delay(&response) {
                return Err(delay(wait));
            }
            if let Some(next) = hostweb::redirect(response.status(), response.headers(), &url) {
                let next = next?;
                if !matches!(response.status().as_u16(), 307 | 308) {
                    post = None;
                }
                if post.is_some() && next.origin() != url.origin() {
                    return Err(Error::Protocol);
                }
                url = next;
                continue;
            }
            return accept(site, response);
        }
        Err(Error::Protocol)
    }
}

fn accept(site: &str, response: Response) -> Result<Response, Error> {
    match response.status().as_u16() {
        416 => return Ok(response),
        403 | 404
            if matches!(
                site,
                "hog.tv" | "sexu.com" | "116pan.xyz" | "giphy.com" | "toplik.pl"
            ) =>
        {
            return Err(delay(3600));
        }
        403 | 404 | 503
            if matches!(
                site,
                "axfc.net" | "open3dlab.com" | "smutba.se" | "sfmlab.com"
            ) =>
        {
            return Err(delay(300));
        }
        404 | 410 => return Err(Error::NotFound),
        401 => return Err(Error::AccountRequired),
        403 => return Err(Error::Restricted),
        429 | 503 => return Err(Error::RateLimited(None)),
        200 | 206 => {}
        _ => return Err(Error::Network),
    }
    let mime = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if mime.contains("mpegurl") || mime.contains("dash+xml") {
        return Err(Error::Unsupported);
    }
    if mime.contains("html")
        || mime.contains("json")
        || mime.contains("xml")
        || mime.starts_with("text/")
            && !response.headers().contains_key(header::CONTENT_DISPOSITION)
    {
        let body = hostweb::read_text(response)?;
        pages::errors(site, &body)?;
        if links::is_cake(site) && body.contains("deleted") {
            return Err(Error::NotFound);
        }
        return Err(Error::Protocol);
    }
    Ok(response)
}
