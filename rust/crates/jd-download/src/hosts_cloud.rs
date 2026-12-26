mod api;
mod links;
mod media;
mod network;
#[cfg(test)]
mod tests;
mod web;
use crate::{
    hostweb::{
        self, Api, CookieJar, Method, Net, Page, Scope, Session,
        text::{decode, first, rx, safe_component, size, url_name},
    },
    probe::Response,
    providers::detection,
    transport::Client,
};
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
pub use links::{ALL_DOMAINS, canonical, is_file, link_id, site_host};
use links::{Link, Site};
use reqwest::Url;
use serde_json::{Value, json};
use std::io;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Invalid file link or response")]
    Invalid,
    #[error("File missing or removed")]
    Missing,
    #[error("Password required")]
    Password,
    #[error("Browser challenge required")]
    Captcha,
    #[error("Premium required")]
    Premium,
    #[error("Account required")]
    Account,
    #[error("Download limit reached, retry in {0}s")]
    RateLimited(u64),
    #[error("File unavailable, retry in {0}s")]
    Unavailable(u64),
    #[error("Access refused")]
    Refused,
    #[error("Unsupported file or transfer")]
    Unsupported,
    #[error("Request failed")]
    Request,
    #[error("Cancelled")]
    Cancelled,
}
impl From<hostweb::Fault> for Error {
    fn from(f: hostweb::Fault) -> Self {
        match f {
            hostweb::Fault::Invalid => Self::Invalid,
            hostweb::Fault::Cancelled => Self::Cancelled,
            hostweb::Fault::Delayed(s) => Self::RateLimited(s),
            hostweb::Fault::Request => Self::Request,
        }
    }
}
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Info {
    pub available: bool,
    pub name: Option<String>,
    pub size: Option<u64>,
    pub restriction: Option<Error>,
}
#[derive(Clone)]
pub struct File {
    site: Site,
    id: String,
    info: Info,
    direct: Url,
    referer: Option<Url>,
    cookies: CookieJar,
    cancel: CancelToken,
    chunks: usize,
    resume: bool,
    preview: bool,
}
type Web<'a> = Session<'a, dyn Api + 'a>;

fn scope(site: Site) -> Scope {
    Scope {
        label: site.host(),
        loopback_var: "JD_HOSTS_CLOUD_LOOPBACK_PORT",
        media: site.allowed(),
        plain_media: false,
    }
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    let link = links::parse(url).ok_or(Error::Invalid)?;
    check_with(&network::Pages::new(link.site)?, url, cancel)
}
fn check_with(api: &dyn Api, url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    File::inspect(api, url, cancel, false).map(|f| f.info)
}

impl File {
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        let link = links::parse(url).ok_or(Error::Invalid)?;
        Self::open(&network::Pages::new(link.site)?, url, cancel)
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
        let site = link.site;
        let mut session = Session::new(api, Some(cancel), site.allowed());
        session.check()?;
        let chunks = match site {
            Site::Ice | Site::Box | Site::Cloud | Site::Stream => usize::MAX,
            Site::Send if link.url.path().starts_with("/pro/") => usize::MAX,
            _ => 1,
        };
        let mut file = Self {
            site,
            id: link.id.clone(),
            info: Info {
                available: true,
                ..Info::default()
            },
            direct: link.url.clone(),
            referer: None,
            cookies: CookieJar::default(),
            cancel: cancel.clone(),
            chunks,
            resume: !matches!(site, Site::Pix | Site::Sync),
            preview: false,
        };
        let result = match site {
            Site::Box => api::box_file(&mut session, &link, &mut file),
            Site::Ice => api::ice(&mut session, &link, &mut file, download),
            Site::Cloud => api::cloud(&mut session, &link, &mut file),
            Site::Transfer => api::transfer(&mut session, &link, &mut file),
            Site::Fichier => web::fichier(&mut session, &link, &mut file, download),
            Site::Dropbox => web::dropbox(&mut session, &link, &mut file),
            Site::Send if chunks > 1 => file.probe(api),
            _ => media::resolve(&mut session, &link, &mut file, download),
        };
        if let Err(err) = result {
            if download
                || !matches!(
                    err,
                    Error::Password
                        | Error::Captcha
                        | Error::Account
                        | Error::Premium
                        | Error::Refused
                )
            {
                return Err(err);
            }
            file.info.restriction = Some(err);
        }
        session.check()?;
        if !(matches!(site, Site::Dropbox | Site::Pix) || site == Site::Send && chunks > 1) {
            file.cookies = session.cookies();
        }
        Ok(file)
    }
    fn target(&mut self, base: &Url, raw: &str) -> Result<(), Error> {
        let mut url = base.join(raw.trim()).map_err(|_| Error::Invalid)?;
        if !links::valid(&url) || !url.host_str().is_some_and(self.site.allowed()) {
            return Err(Error::Refused);
        }
        url.set_scheme("https").map_err(|()| Error::Invalid)?;
        url.set_fragment(None);
        self.direct = url;
        Ok(())
    }
    fn metadata(&mut self, name: Option<&str>, bytes: Option<u64>) {
        self.info.name = name.and_then(|v| safe_component(&decode(v)));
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
        self.resume
    }
    #[must_use]
    pub fn max_chunks(&self, requested: usize) -> usize {
        requested.clamp(1, self.chunks)
    }
    pub fn get(&self, client: &Client, headers: &HeaderMap) -> io::Result<Response> {
        self.fetch(&Net::with_client(client.clone(), scope(self.site)), headers)
    }
}
fn headers(pairs: &[(&'static str, &str)]) -> Result<HeaderMap, Error> {
    let mut map = HeaderMap::new();
    for &(key, value) in pairs {
        map.insert(
            key,
            HeaderValue::from_str(value).map_err(|_| Error::Invalid)?,
        );
    }
    Ok(map)
}
fn parse_url(raw: &str) -> Result<Url, Error> {
    Url::parse(raw).map_err(|_| Error::Invalid)
}
fn status(code: u16, body: &str) -> Result<(), Error> {
    if detection::detect_page_challenge(code, None, body).is_some() {
        return Err(Error::Captcha);
    }
    match code {
        200..=299 => Ok(()),
        404 | 410 => Err(Error::Missing),
        401 => Err(Error::Account),
        403 => Err(Error::Refused),
        429 => Err(Error::RateLimited(300)),
        500..=599 => Err(Error::Unavailable(300)),
        _ => Err(Error::Invalid),
    }
}
fn json_page(page: &Page) -> Result<Value, Error> {
    status(page.status, &page.body)?;
    serde_json::from_str(&page.body).map_err(|_| Error::Invalid)
}
fn number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}
fn string(value: &Value) -> Result<&str, Error> {
    value
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(Error::Invalid)
}
