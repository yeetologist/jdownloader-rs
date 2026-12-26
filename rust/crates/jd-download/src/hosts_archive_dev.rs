mod cloud;
mod gallery;
mod links;
mod pages;
#[cfg(test)]
mod tests;
mod web;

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
use links::param;
pub use links::{ALL_DOMAINS, canonical, is_file, link_id, site_host};
use reqwest::Url;
use serde_json::Value;
use std::io;
use web::{checked, join, json, scope};

pub const LOOPBACK_VAR: &str = "JD_HOSTS_ARCHIVE_DEV_LOOPBACK_PORT";
pub const MAX_CHUNKS: usize = crate::providers::DIRECT_MAX_CHUNKS;
type Web<'a> = Session<'a, dyn Api + 'a>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Invalid URL or response")]
    Invalid,
    #[error("File not found")]
    Missing,
    #[error("Private or protected file")]
    Private,
    #[error("Account required")]
    AccountRequired,
    #[error("Browser verification required")]
    Captcha,
    #[error("Request failed")]
    Request,
    #[error("Temporarily unavailable for {0} seconds")]
    Unavailable(u64),
    #[error("Cancelled")]
    Cancelled,
    #[error("Unsupported file or collection")]
    Unsupported,
}
impl From<Fault> for Error {
    fn from(value: Fault) -> Self {
        match value {
            Fault::Invalid => Self::Invalid,
            Fault::Request => Self::Request,
            Fault::Cancelled => Self::Cancelled,
            Fault::Delayed(t) => Self::Unavailable(t),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub available: bool,
    pub name: Option<String>,
    pub size: Option<u64>,
    pub restriction: Option<Error>,
}
#[derive(Clone)]
pub struct File {
    host: &'static str,
    id: String,
    info: Info,
    source: Url,
    media: Url,
    fallback: Option<Url>,
    cookies: CookieJar,
    cancel: CancelToken,
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    check_with(&Net::new(scope())?, url, cancel)
}
fn check_with(api: &dyn Api, url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    match File::inspect(api, url, cancel, false) {
        Ok(f) => Ok(f.info),
        Err(e @ (Error::AccountRequired | Error::Private | Error::Captcha)) => Ok(Info {
            available: false,
            name: None,
            size: None,
            restriction: Some(e),
        }),
        Err(e) => Err(e),
    }
}
impl File {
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
        let link = links::parse(url).ok_or(Error::Invalid)?;
        let mut session = Session::new(api, Some(cancel), web::pages(link.host));
        session.check()?;
        let name = link
            .url
            .path()
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .and_then(url_name);
        let mut file = Self {
            host: link.host,
            id: link.id,
            info: Info {
                available: true,
                name,
                size: None,
                restriction: None,
            },
            source: link.url.clone(),
            media: link.url,
            fallback: None,
            cookies: CookieJar::default(),
            cancel: cancel.clone(),
        };
        match file.host {
            "terabox.com" => return Err(Error::AccountRequired),
            "onedrive.live.com" => file.drive(&mut session)?,
            "cloud.mail.ru" if file.source.host_str() == Some(file.host) => {
                file.mail(&mut session, download)?;
            }
            "civitai.com" if file.source.path().starts_with("/images/") => {
                file.civitai(&mut session)?;
            }
            "kemono.cr" | "coomer.st" | "pawchive.pw"
                if !file.source.path().starts_with("/data/") =>
            {
                file.post(&mut session)?;
            }
            "pinterest.com" => file.pin(&mut session)?,
            "apkmirror.com" | "moddb.com" | "uploadhaven.com" | "nexusmods.com" => {
                file.website(&mut session, download)?;
            }
            _ => {
                file.probe(api)?;
                return Ok(file);
            }
        }
        session.check()?;
        file.cookies = session.cookies();
        if download {
            if let Some(error) = file.info.restriction {
                return Err(error);
            }
            file.validate(&file.media)?;
        }
        Ok(file)
    }
    fn metadata(&mut self, name: Option<&str>, bytes: Option<u64>) {
        if let Some(name) = name.and_then(|v| safe_component(&decode(v))) {
            self.info.name = Some(name);
        }
        self.info.size = bytes;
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
        self.host != "pinterest.com"
            && !(self.host == "archive.org"
                && rx!(r"\.(?:zip|rar|7z|gz|tar|lz)/.+").is_match(self.source.path()))
    }
    #[must_use]
    pub fn max_chunks(&self, requested: usize) -> usize {
        if !self.resumable()
            || matches!(
                self.host,
                "tumblr.com" | "kemono.cr" | "coomer.st" | "pawchive.pw" | "uploadhaven.com"
            )
        {
            1
        } else {
            requested.clamp(1, MAX_CHUNKS)
        }
    }
    pub fn get(&self, client: &Client, headers: &HeaderMap) -> io::Result<Response> {
        self.fetch(&Net::with_client(client.clone(), scope()), headers)
    }
}
