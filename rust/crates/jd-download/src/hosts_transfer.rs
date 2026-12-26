mod links;
mod pages;
mod rest;
#[cfg(test)]
mod tests;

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

pub const LOOPBACK_VAR: &str = "JD_HOSTS_TRANSFER_LOOPBACK_PORT";
pub const MAX_CHUNKS: usize = crate::providers::DIRECT_MAX_CHUNKS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Invalid host response or URL")]
    Invalid,
    #[error("File not found")]
    Missing,
    #[error("Account or password required")]
    Private,
    #[error("Browser verification required")]
    Captcha,
    #[error("Request failed")]
    Request,
    #[error("Temporarily unavailable for {0} seconds")]
    Unavailable(u64),
    #[error("Cancelled")]
    Cancelled,
    #[error("Multiple files require a selection")]
    Unsupported,
}
impl From<Fault> for Error {
    fn from(value: Fault) -> Self {
        match value {
            Fault::Invalid => Self::Invalid,
            Fault::Request => Self::Request,
            Fault::Cancelled => Self::Cancelled,
            Fault::Delayed(s) => Self::Unavailable(s),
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
}

struct Item {
    name: String,
    size: Option<u64>,
    media: Option<Url>,
    id: Option<String>,
}

impl Item {
    fn new(name: &str, size: Option<u64>) -> Self {
        Self {
            name: name.to_owned(),
            size,
            media: None,
            id: None,
        }
    }
    fn direct(&mut self, raw: &str) -> Result<(), Error> {
        self.media = Some(Url::parse(raw).map_err(|_| Error::Invalid)?);
        Ok(())
    }
}

fn scope() -> Scope {
    Scope {
        label: "Transfer",
        loopback_var: LOOPBACK_VAR,
        media: |h| ALL_DOMAINS.iter().any(|d| links::allowed(d, h)),
        plain_media: false,
    }
}

fn pages_for(site: &str) -> fn(&str) -> bool {
    match site {
        "upload.ee" => |h| on_domain(h, "upload.ee"),
        "fileditchfiles.st" => |h| links::allowed("fileditchfiles.st", h),
        "ufile.io" => |h| links::allowed("ufile.io", h),
        "files.fm" => |h| on_domain(h, "files.fm"),
        "filemail.com" => |h| links::allowed("filemail.com", h),
        "jumpshare.com" => |h| on_domain(h, "jumpshare.com"),
        "sendgb.com" => |h| h == "api.sendgb.com",
        "transfernow.net" => |h| h == "www.transfernow.net",
        "fromsmash.com" => |h| h == "iam.eu-central-1.fromsmash.co",
        "easyupload.io" => |h| on_domain(h, "easyupload.io"),
        "dropmefiles.com" => |h| on_domain(h, "dropmefiles.com"),
        "transfer.it" => |h| h == "bt7.api.mega.co.nz",
        "gigafile.nu" => |h| on_domain(h, "gigafile.nu"),
        "modsfire.com" => |h| on_domain(h, "modsfire.com"),
        _ => |_| false,
    }
}

fn validate(page: &Page) -> Result<(), Error> {
    match page.status {
        404 | 410 => Err(Error::Missing),
        _ if rx!(r"cf-chl-|cf-turnstile|challenge-platform|pow_challenge|h-captcha")
            .is_match(&page.body) =>
        {
            Err(Error::Captcha)
        }
        401 | 403 => Err(Error::Private),
        429 | 503 => Err(Error::Unavailable(300)),
        200..=299 => Ok(()),
        _ => Err(Error::Request),
    }
}

fn inspect(
    api: &dyn Api,
    url: &Url,
    cancel: &CancelToken,
    download: bool,
    token: Option<&str>,
    put: rest::Put,
) -> Result<(Item, CookieJar, Link), Error> {
    let link = links::parse(url).ok_or(Error::Invalid)?;
    let mut web = Session::new(api, Some(cancel), pages_for(link.host));
    let mut item = match link.host {
        "filemail.com" => rest::mail(&link, &mut web)?,
        "sendgb.com" => rest::send(&link, &mut web, download)?,
        "transfernow.net" => rest::now(&link, &mut web, download)?,
        "fromsmash.com" => rest::smash(&link, &mut web, put)?,
        "transfer.it" => rest::transfer(&link, &mut web)?,
        _ => pages::read(&link, &mut web, download, token)?,
    };
    item.name = safe_component(&item.name).ok_or(Error::Invalid)?;
    if let Some(media) = &item.media {
        check_media(link.host, media)?;
    }
    Ok((item, web.cookies(), link))
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    let (item, _, _) = inspect(&Net::new(scope())?, url, cancel, false, None, rest::put)?;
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
        Self::resolve_with(&Net::new(scope())?, url, cancel, None, rest::put)
    }
    pub fn with_captcha(url: &Url, cancel: &CancelToken, token: &str) -> Result<Self, Error> {
        Self::resolve_with(&Net::new(scope())?, url, cancel, Some(token), rest::put)
    }
    pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
        check(url, cancel)
    }
    fn resolve_with(
        api: &dyn Api,
        url: &Url,
        cancel: &CancelToken,
        token: Option<&str>,
        put: rest::Put,
    ) -> Result<Self, Error> {
        let (item, cookies, link) = inspect(api, url, cancel, true, token, put)?;
        Ok(Self {
            info: Info {
                name: item.name,
                size: item.size,
                available: true,
            },
            id: item.id.or_else(|| link_id(url)).ok_or(Error::Invalid)?,
            host: link.host,
            media: item.media.ok_or(Error::Invalid)?,
            referer: link.url,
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
        true
    }
    #[must_use]
    pub fn max_chunks(&self, requested: usize) -> usize {
        requested.clamp(
            1,
            match self.host {
                "modsfire.com" | "easyupload.io" | "files.fm" | "ufile.io" => 1,
                "transfer.it" => 5,
                _ => MAX_CHUNKS,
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
            match response.status().as_u16() {
                403 | 404 if matches!(self.host, "filemail.com" | "jumpshare.com" | "ufile.io") => {
                    return Err(Error::Unavailable(3600));
                }
                403 | 404
                    if matches!(
                        self.host,
                        "gigafile.nu" | "fromsmash.com" | "transfernow.net"
                    ) =>
                {
                    return Err(Error::Unavailable(300));
                }
                404 | 410 => return Err(Error::Missing),
                401 | 403 => return Err(Error::Private),
                429 | 503 => return Err(Error::Unavailable(300)),
                509 => {
                    return Err(Error::Unavailable(
                        response
                            .headers()
                            .get("x-mega-time-left")
                            .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
                            .unwrap_or_default()
                            .max(1800),
                    ));
                }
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
                || mime.starts_with("text/")
                    && !response.headers().contains_key(header::CONTENT_DISPOSITION)
            {
                let body = hostweb::read_text(response)?;
                return Err(if body.contains("ダウンロードキーが異なります") {
                    Error::Private
                } else {
                    Error::Invalid
                });
            }
            return Ok(response);
        }
        Err(Error::Invalid)
    }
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
    Ok(())
}
