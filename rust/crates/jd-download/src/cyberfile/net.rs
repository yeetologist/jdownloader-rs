use super::{Error, known_host, media_host};
use crate::{probe::Response, transport::Client};
use http::{HeaderMap, HeaderValue, StatusCode, header};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use std::{io::Read, sync::OnceLock, time::Duration};

pub(crate) const UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:128.0) Gecko/20100101 Firefox/128.0";
const LIMIT: u64 = 4 << 20;
const MAX_REDIRECTS: usize = 5;
const MAX_COOKIES: usize = 32;

pub(crate) trait Api: Send + Sync {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
    ) -> std::io::Result<Response>;
    fn post(
        &self,
        url: &Url,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> std::io::Result<Response>;
    fn pause(&self, wait: Duration) {
        std::thread::sleep(wait);
    }
}

#[derive(Clone)]
pub(crate) struct Net {
    client: Client,
    loopback: Option<u16>,
}

fn loopback() -> Option<u16> {
    static PORT: OnceLock<Option<u16>> = OnceLock::new();
    *PORT.get_or_init(|| {
        std::env::var(super::LOOPBACK_VAR)
            .ok()
            .and_then(|p| p.parse::<u16>().ok())
            .filter(|p| *p != 0)
    })
}

impl Net {
    pub(crate) fn new() -> Result<Self, Error> {
        Ok(Self::with_client(
            Client::new().map_err(|_| Error::Request)?,
        ))
    }

    pub(crate) fn with_client(client: Client) -> Self {
        Self {
            client,
            loopback: loopback(),
        }
    }

    fn target(&self, url: &Url) -> std::io::Result<String> {
        let host = url.host_str().unwrap_or_default();
        if url.scheme() != "https"
            || !media_host(host)
            || url.port().is_some()
            || !url.username().is_empty()
        {
            return Err(std::io::Error::other("CyberFile URL rejected"));
        }
        Ok(match self.loopback {
            Some(port) => {
                let mut local = format!("http://127.0.0.1:{port}{}", url.path());
                if let Some(q) = url.query() {
                    local.push('?');
                    local.push_str(q);
                }
                local
            }
            None => url.as_str().to_owned(),
        })
    }
}

impl Api for Net {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
    ) -> std::io::Result<Response> {
        self.client
            .get_as(&self.target(url)?, headers, cookie, None, Some(UA))
    }

    fn post(
        &self,
        url: &Url,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> std::io::Result<Response> {
        self.client
            .post_form_as(&self.target(url)?, body, cookie, Some(UA))
    }
}

pub(super) struct Page {
    pub url: Url,
    pub status: u16,
    pub body: String,
    pub html: bool,
    pub downloadable: bool,
}

pub(super) enum Method {
    Get,
    Post(String),
}

pub(super) struct Session<'a, A: Api + ?Sized> {
    pub api: &'a A,
    cookies: Vec<(String, String)>,
    cancel: Option<&'a CancelToken>,
}

pub(super) fn redirect(
    status: StatusCode,
    headers: &HeaderMap,
    base: &Url,
) -> Option<Result<Url, Error>> {
    if !status.is_redirection() {
        return None;
    }
    let location = headers.get(header::LOCATION).and_then(|v| v.to_str().ok());
    Some(
        location
            .and_then(|l| base.join(l).ok())
            .ok_or(Error::Invalid),
    )
}

fn page_type(headers: &HeaderMap) -> (bool, bool) {
    let mime = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let html = mime.contains("html");
    let text = mime.is_empty()
        || html
        || mime.contains("json")
        || mime.starts_with("text/")
        || mime.contains("javascript");
    let attachment = headers
        .get(header::CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().contains("attachment"));
    (html, !text || attachment)
}

pub(super) fn read_text(response: Response) -> Result<String, Error> {
    let mut bytes = Vec::new();
    response
        .into_body()
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Request)?;
    if bytes.len() as u64 > LIMIT {
        return Err(Error::Invalid);
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

impl<'a, A: Api + ?Sized> Session<'a, A> {
    pub(super) fn new(api: &'a A, cancel: Option<&'a CancelToken>) -> Self {
        Self {
            api,
            cookies: Vec::new(),
            cancel,
        }
    }

    pub(super) fn check(&self) -> Result<(), Error> {
        if self.cancel.is_some_and(CancelToken::is_cancelled) {
            return Err(Error::Cancelled);
        }
        Ok(())
    }

    pub(super) fn pause(&self, seconds: u64) -> Result<(), Error> {
        for _ in 0..seconds.saturating_mul(4) {
            self.check()?;
            self.api.pause(Duration::from_millis(250));
        }
        self.check()
    }

    fn cookie(&self) -> Option<HeaderValue> {
        if self.cookies.is_empty() {
            return None;
        }
        let joined = self
            .cookies
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("; ");
        HeaderValue::from_str(&joined).ok()
    }

    fn absorb(&mut self, headers: &HeaderMap) {
        for value in headers.get_all(header::SET_COOKIE) {
            let Some(pair) = value.to_str().ok().and_then(|v| v.split(';').next()) else {
                continue;
            };
            let Some((name, val)) = pair.split_once('=') else {
                continue;
            };
            let (name, val) = (name.trim(), val.trim());
            if name.is_empty() || name.len() > 128 || val.len() > 4096 {
                continue;
            }
            self.cookies.retain(|(k, _)| k != name);
            if !val.is_empty() && val != "deleted" && self.cookies.len() < MAX_COOKIES {
                self.cookies.push((name.to_owned(), val.to_owned()));
            }
        }
    }

    pub(super) fn page(&mut self, method: Method, start: &Url) -> Result<Page, Error> {
        let mut url = start.clone();
        let mut method = method;
        for _ in 0..=MAX_REDIRECTS {
            self.check()?;
            if url.scheme() != "https" || !url.host_str().is_some_and(known_host) {
                return Err(Error::Invalid);
            }
            let response = match &method {
                Method::Get => self.api.get(&url, &HeaderMap::new(), self.cookie()),
                Method::Post(body) => self.api.post(&url, body.clone(), self.cookie()),
            }
            .map_err(|_| Error::Request)?;
            self.absorb(response.headers());
            if let Some(next) = redirect(response.status(), response.headers(), &url) {
                url = next?;
                method = Method::Get;
                continue;
            }
            let status = response.status().as_u16();
            let (html, downloadable) = page_type(response.headers());
            if downloadable && response.status().is_success() {
                return Ok(Page {
                    url,
                    status,
                    body: String::new(),
                    html,
                    downloadable,
                });
            }
            let body = read_text(response)?;
            return Ok(Page {
                url,
                status,
                body,
                html,
                downloadable: false,
            });
        }
        Err(Error::Invalid)
    }
}
