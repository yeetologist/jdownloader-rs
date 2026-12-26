mod api;
mod pages;
mod swiss;
#[cfg(test)]
mod tests;
mod url;
mod web;
use crate::{
    hostweb::{
        self, Api, CookieJar, Fault, Method, Page, Session,
        text::{decode, first, rx, safe_component, size, url_name},
    },
    probe::Response,
    providers::detection,
    transport::Client,
};
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use serde_json::Value;
use std::io;
pub use url::{ALL_DOMAINS, canonical, is_file, link_id, site_host};
use url::{Link, join};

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
    host: &'static str,
    id: String,
    info: Info,
    media: Url,
    referer: Option<Url>,
    cookies: CookieJar,
    token: Option<HeaderValue>,
    zip: bool,
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    check_with(&web::Network::new()?, url, cancel)
}

fn check_with(api: &impl Api, url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    match File::inspect(api, url, cancel, false, None) {
        Ok(file) => Ok(file.info),
        Err(e @ (Error::Password | Error::Captcha | Error::Account | Error::Premium)) => Ok(Info {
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
        Self::open(&web::Network::new()?, url, cancel)
    }

    pub fn resolve_with_turnstile(
        url: &Url,
        cancel: &CancelToken,
        response: &str,
    ) -> Result<Self, Error> {
        Self::inspect(&web::Network::new()?, url, cancel, true, Some(response))
    }

    pub(crate) fn open(api: &impl Api, url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::inspect(api, url, cancel, true, None)
    }

    fn inspect(
        api: &impl Api,
        url: &Url,
        cancel: &CancelToken,
        download: bool,
        answer: Option<&str>,
    ) -> Result<Self, Error> {
        let link = Link::parse(url).ok_or(Error::Unsupported)?;
        let mut session = Session::new(api, Some(cancel), link.pages());
        session.check()?;
        let fallback = match link.host {
            "fuckingfast.co" => url.fragment().and_then(url_name),
            "transfer.sh" => link.url.path().rsplit('/').next().and_then(url_name),
            "filebin.net" => Some(format!("{}.zip", link.id)),
            _ => None,
        };
        let mut file = Self {
            host: link.host,
            id: link.key(),
            info: Info {
                available: true,
                name: fallback.or_else(|| safe_component(&link.id)),
                size: None,
                restriction: None,
            },
            media: link.url.clone(),
            referer: None,
            cookies: CookieJar::default(),
            token: None,
            zip: false,
        };
        let answer = answer.filter(|a| !a.is_empty());
        match file.host {
            "swisstransfer.com" => file.swiss(&mut session, &link, download)?,
            "vikingfile.com" | "krakenfiles.com" => {
                file.challenge(&mut session, &link, download, answer)?;
            }
            "rootz.so" => file.rootz(&mut session, &link)?,
            "workupload.com" => file.work(&mut session, &link, download)?,
            _ => file.page(&mut session, &link, download, answer)?,
        }
        if download {
            if let Some(e) = file.info.restriction {
                return Err(e);
            }
            file.validate(&file.media)?;
        }
        file.cookies = session.cookies();
        session.check()?;
        if download && file.host == "sourceforge.net" {
            file.probe_mirror(api)?;
            session.check()?;
        }
        Ok(file)
    }

    fn metadata(&mut self, name: Option<&str>, bytes: Option<u64>) {
        if let Some(name) = name.and_then(|n| safe_component(&decode(n))) {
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
        !self.zip && !matches!(self.host, "workupload.com" | "krakenfiles.com")
    }
    #[must_use]
    pub fn max_chunks(&self, requested: usize) -> usize {
        let cap = match self.host {
            "qiwi.gg" | "krakenfiles.com" | "workupload.com" => 1,
            "rootz.so" => 5,
            "transfer.sh" => 4,
            "sourceforge.net" => 2,
            _ if self.zip => 1,
            _ => usize::MAX,
        };
        requested.clamp(1, cap)
    }
    pub fn get(&self, client: &Client, headers: &HeaderMap) -> io::Result<Response> {
        self.fetch(&web::Network::with_client(client.clone()), headers)
    }
}
