mod links;
mod media;
mod pages;
mod shares;
#[cfg(test)]
mod tests;
mod web;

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
use web::{checked, get, join, scope, status, validate};

pub const LOOPBACK_VAR: &str = "JD_HOSTS_WAVE4_E_ALLOW_LOOPBACK";
pub const MAX_CHUNKS: usize = crate::providers::DIRECT_MAX_CHUNKS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Invalid URL")]
    InvalidUrl,
    #[error("File not found")]
    NotFound,
    #[error("Restricted file")]
    Restricted,
    #[error("Captcha required")]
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
fn delay(secs: u64) -> Error {
    Error::RateLimited(Some(Duration::from_secs(secs)))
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
type Web<'a> = Session<'a, dyn Api + 'a>;
#[derive(Clone)]
pub struct File {
    info: Info,
    media: Url,
    post: Option<String>,
    referer: Url,
    cookies: CookieJar,
    cancel: CancelToken,
}
struct Item {
    info: Info,
    media: Option<Url>,
    post: Option<String>,
}
impl Item {
    fn new(link: &Link) -> Self {
        let site = link.site;
        let max_chunks = match site {
            "bibeltv.de" | "zerofs.link" | "streamup.ws" | "vizey.co" | "uploadcafe.com"
            | "windfiles.com" => MAX_CHUNKS,
            _ => 1,
        };
        let name = match site {
            "9cloud.us" => format!("{}.zip", link.key),
            "vidsonic.net" | "streamup.ws" | "lixstream.com" | "vizey.co" | "bibeltv.de" => {
                format!("{}.mp4", link.key)
            }
            _ => link.key.clone(),
        };
        Self {
            info: Info {
                id: link.id(),
                canonical: link.url.as_str().to_owned(),
                site,
                name,
                size: None,
                resumable: site != "idrive.com",
                max_chunks,
            },
            media: None,
            post: None,
        }
    }
    fn metadata(&mut self, name: Option<&str>, bytes: Option<&str>) {
        if let Some(name) = name {
            self.info.name = decode(name.trim());
        }
        if let Some(bytes) = bytes {
            self.info.size = size(bytes, Some(true));
        }
    }
    fn direct(&mut self, base: &Url, raw: &str) -> Result<(), Error> {
        let url = join(base, raw)?;
        checked(self.info.site, &url)?;
        self.media = Some(url);
        Ok(())
    }
}
fn json(body: &str) -> Result<Value, Error> {
    serde_json::from_str(body).map_err(|_| Error::Protocol)
}
fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str, Error> {
    v[k].as_str()
        .filter(|s| !s.is_empty())
        .ok_or(Error::Protocol)
}
fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}

fn inspect(
    url: &Url,
    cancel: &CancelToken,
    download: bool,
) -> Result<(Item, CookieJar, Url), Error> {
    let link = links::parse(url.as_str())?;
    let api = Net::new(scope())?;
    let mut web = Session::new(&api as &dyn Api, Some(cancel), web::pages(link.site));
    web.check()?;
    let mut item = Item::new(&link);
    let mut cookies = None;
    match link.site {
        "stackstorage.com" => shares::stack(&link, &mut web, &mut item)?,
        "idrive.com" => cookies = Some(shares::drive(&link, &mut web, &mut item, download)?),
        "lixstream.com" | "vizey.co" | "streamup.ws" | "vidsonic.net" | "bibeltv.de"
        | "slideshare.net" | "novelcool.com" => media::read(&link, &mut web, &mut item, download)?,
        _ => pages::read(&link, &mut web, &mut item, download)?,
    }
    web.check()?;
    item.info.name = safe_component(&item.info.name).ok_or(Error::Protocol)?;
    let referer = web.last_url().cloned().unwrap_or(link.url);
    Ok((item, cookies.unwrap_or_else(|| web.cookies()), referer))
}
pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    Ok(inspect(url, cancel, false)?.0.info)
}
impl File {
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::open(url, cancel)
    }
    pub fn open(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        let (item, cookies, referer) = inspect(url, cancel, true)?;
        Ok(Self {
            info: item.info,
            media: item.media.ok_or(Error::Protocol)?,
            post: item.post,
            referer,
            cookies,
            cancel: cancel.clone(),
        })
    }
    pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
        check(url, cancel)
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
}
