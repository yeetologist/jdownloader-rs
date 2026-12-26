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
    transport::Client,
};
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
pub use links::{ALL_DOMAINS, canonical, is_file, link_id, site_host};
use links::{Host, Link};
use reqwest::Url;
use serde_json::{Value, json};
use std::io;

pub const LOOPBACK_VAR: &str = "JD_HOSTS_CLASSIC_LOOPBACK_PORT";
pub const MAX_CHUNKS: usize = crate::providers::DIRECT_MAX_CHUNKS;

fn scope() -> Scope {
    Scope {
        label: "Classic",
        loopback_var: LOOPBACK_VAR,
        media: links::network,
        plain_media: false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Invalid file or host response")]
    Invalid,
    #[error("File missing or expired")]
    Missing,
    #[error("Password required")]
    Password,
    #[error("Captcha required")]
    Captcha,
    #[error("Premium access required")]
    Premium,
    #[error("Account required")]
    Account,
    #[error("Rate limited for {0} seconds")]
    RateLimited(u64),
    #[error("File temporarily unavailable for {0} seconds")]
    Unavailable(u64),
    #[error("Download refused")]
    Refused,
    #[error("Free download slots full")]
    Slots,
    #[error("Unsupported file URL")]
    Unsupported,
    #[error("File request failed")]
    Request,
    #[error("Download cancelled")]
    Cancelled,
}
impl From<Fault> for Error {
    fn from(f: Fault) -> Self {
        match f {
            Fault::Invalid => Self::Invalid,
            Fault::Delayed(s) => Self::RateLimited(s),
            Fault::Request => Self::Request,
            Fault::Cancelled => Self::Cancelled,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub available: bool,
    pub name: Option<String>,
    pub size: Option<u64>,
    pub restriction: Option<Error>,
}

#[derive(Clone)]
pub struct File {
    host: Host,
    id: String,
    info: Info,
    media: Url,
    referer: Url,
    cookies: CookieJar,
    cancel: CancelToken,
}

struct Flow<'a> {
    web: Session<'a, dyn Api + 'a>,
    link: Link,
    info: Info,
    answer: Option<&'a str>,
}

impl<'a> Flow<'a> {
    fn new(
        api: &'a dyn Api,
        url: &Url,
        cancel: &'a CancelToken,
        answer: Option<&'a str>,
    ) -> Result<Self, Error> {
        let link = links::parse(url).ok_or(Error::Invalid)?;
        let web = Session::new(api, Some(cancel), link.host.allowed());
        Ok(Self {
            web,
            link,
            answer,
            info: Info {
                available: true,
                name: None,
                size: None,
                restriction: None,
            },
        })
    }

    fn response(&self) -> Result<&'a str, Error> {
        self.answer
            .filter(|v| !v.trim().is_empty())
            .ok_or(Error::Captcha)
    }

    fn wait(&self, s: u64) -> Result<(), Error> {
        if s > 120 {
            return Err(Error::RateLimited(s));
        }
        Ok(self.web.pause(s)?)
    }

    fn run(&mut self, download: bool) -> Result<Option<Url>, Error> {
        let media = match self.link.host {
            Host::Fikper => self.fikper(download)?,
            Host::Filer => self.filer(download)?,
            Host::Disk => self.disk(download)?,
            Host::Nitro => self.nitro(download)?,
            _ => self.website(download)?,
        };
        if let Some(url) = &media {
            validate(self.link.host, url)?;
        }
        Ok(media)
    }
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    check_with(&Net::new(scope())?, url, cancel)
}
fn check_with(api: &dyn Api, url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    let mut flow = Flow::new(api, url, cancel, None)?;
    match flow.run(false) {
        Ok(_) => {}
        Err(e @ (Error::Captcha | Error::Account | Error::Password | Error::Premium)) => {
            flow.info.available = flow.info.name.is_some();
            flow.info.restriction = Some(e);
        }
        Err(e) => return Err(e),
    }
    Ok(flow.info)
}

impl File {
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::open(&Net::new(scope())?, url, cancel)
    }
    pub fn resolve_with_captcha(
        url: &Url,
        cancel: &CancelToken,
        response: &str,
    ) -> Result<Self, Error> {
        Self::resolve_with(&Net::new(scope())?, url, cancel, Some(response))
    }
    pub(crate) fn open(api: &dyn Api, url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::resolve_with(api, url, cancel, None)
    }
    fn resolve_with(
        api: &dyn Api,
        url: &Url,
        cancel: &CancelToken,
        answer: Option<&str>,
    ) -> Result<Self, Error> {
        let mut flow = Flow::new(api, url, cancel, answer)?;
        let media = flow.run(true)?.ok_or(Error::Invalid)?;
        Ok(Self {
            host: flow.link.host,
            id: flow.link.key,
            info: flow.info,
            media,
            referer: flow.link.url,
            cookies: flow.web.cookies(),
            cancel: cancel.clone(),
        })
    }
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.info.name.as_deref()
    }
    #[must_use]
    pub fn size(&self) -> Option<u64> {
        self.info.size
    }
    #[must_use]
    pub fn id(&self) -> String {
        self.id.clone()
    }
    #[must_use]
    pub fn resumable(&self) -> bool {
        match self.host {
            Host::Alfa | Host::Fikper | Host::Nitro => false,
            Host::Mother => rx!(r"\.(mp4|flv)$").is_match(self.media.path()),
            _ => true,
        }
    }
    #[must_use]
    pub fn max_chunks(&self, requested: usize) -> usize {
        requested.clamp(
            1,
            match self.host {
                Host::Shared => 10,
                Host::Disk | Host::Drop => MAX_CHUNKS,
                _ => 1,
            },
        )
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
        headers.remove(header::COOKIE);
        headers.remove(header::AUTHORIZATION);
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            validate(self.host, &url)?;
            let referer = if url.host_str() == self.referer.host_str() {
                self.referer.as_str()
            } else {
                &self.referer[..url::Position::BeforePath]
            };
            headers.insert(
                header::REFERER,
                HeaderValue::from_str(referer).map_err(|_| Error::Invalid)?,
            );
            let response = api
                .get(&url, &headers, jar.header_for(&url))
                .map_err(|_| Error::Request)?;
            jar.absorb(&url, response.headers());
            if let Some(wait) = crate::retry::response_delay(&response) {
                return Err(Error::RateLimited(wait));
            }
            if let Some(next) = hostweb::redirect(response.status(), response.headers(), &url) {
                url = next?;
                continue;
            }
            match response.status().as_u16() {
                404 | 410 => return Err(Error::Missing),
                401 | 403 => return Err(Error::Refused),
                429 => return Err(Error::RateLimited(300)),
                416 => return Ok(response),
                200 | 206 => {}
                _ => return Err(Error::Request),
            }
            let mime = response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_ascii_lowercase();
            if mime.contains("html")
                || mime.contains("json")
                || mime.contains("xml")
                || mime.contains("mpegurl")
                || mime.starts_with("text/")
                    && !response.headers().contains_key(header::CONTENT_DISPOSITION)
            {
                return Err(Error::Invalid);
            }
            return Ok(response);
        }
        Err(Error::Invalid)
    }
}

fn validate(host: Host, url: &Url) -> Result<(), Error> {
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || !url.host_str().is_some_and(host.allowed())
    {
        return Err(Error::Invalid);
    }
    Ok(())
}
fn join(url: &Url, s: &str) -> Result<Url, Error> {
    if s.trim().is_empty() {
        return Err(Error::Invalid);
    }
    url.join(s).map_err(|_| Error::Invalid)
}
fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}
fn string(v: &Value) -> Result<&str, Error> {
    v.as_str().filter(|v| !v.is_empty()).ok_or(Error::Invalid)
}
fn json_body(page: &Page) -> Result<Value, Error> {
    serde_json::from_str(&page.body).map_err(|_| Error::Invalid)
}
fn form(values: &[(&str, &str)]) -> String {
    url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(values)
        .finish()
}
