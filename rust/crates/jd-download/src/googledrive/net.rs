use super::{Error, is_account_host, is_google_host};
use crate::{probe::Response, transport::Client};
use http::{HeaderMap, HeaderValue, StatusCode, header};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use std::{io::Read, sync::OnceLock};

pub(crate) const UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:128.0) Gecko/20100101 Firefox/128.0";
const LIMIT: u64 = 8 << 20;
const MAX_REDIRECTS: usize = 6;
const MAX_COOKIES: usize = 32;

pub(crate) trait Api: Send + Sync {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
        referer: Option<&str>,
    ) -> std::io::Result<Response>;
    fn post(
        &self,
        url: &Url,
        headers: &HeaderMap,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> std::io::Result<Response>;
}

#[derive(Clone)]
pub(crate) struct Net {
    client: Client,
    loopback: Option<u16>,
}

pub(crate) fn loopback() -> Option<u16> {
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

    pub(crate) fn target(&self, url: &Url) -> std::io::Result<(String, Option<HeaderValue>)> {
        let host = url.host_str().unwrap_or_default();
        if url.scheme() != "https"
            || !is_google_host(host)
            || url.port().is_some()
            || url.password().is_some()
            || !url.username().is_empty()
        {
            return Err(std::io::Error::other("Google Drive URL rejected"));
        }
        Ok(match self.loopback {
            Some(port) => {
                let mut local = format!("http://127.0.0.1:{port}{}", url.path());
                if let Some(q) = url.query() {
                    local.push('?');
                    local.push_str(q);
                }
                (local, HeaderValue::from_str(host).ok())
            }
            None => (url.as_str().to_owned(), None),
        })
    }
}

impl Api for Net {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
        referer: Option<&str>,
    ) -> std::io::Result<Response> {
        let (target, test_host) = self.target(url)?;
        let mut merged = headers.clone();
        if let Some(host) = test_host {
            merged.insert(header::HeaderName::from_static("x-test-host"), host);
        }
        self.client
            .get_with_headers(&target, &merged, cookie, referer, Some(UA))
    }

    fn post(
        &self,
        url: &Url,
        headers: &HeaderMap,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> std::io::Result<Response> {
        let (target, test_host) = self.target(url)?;
        let mut merged = headers.clone();
        if let Some(host) = test_host {
            merged.insert(header::HeaderName::from_static("x-test-host"), host);
        }
        self.client
            .post_with_headers(&target, &merged, body, cookie, None, Some(UA))
    }
}

pub(crate) struct Page {
    pub url: Url,
    pub status: u16,
    pub body: String,
}

pub(crate) struct Session<'a, A: Api + ?Sized> {
    pub api: &'a A,
    cookies: Vec<(String, String)>,
    cancel: Option<&'a CancelToken>,
}

pub(crate) fn redirect(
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

pub(crate) fn is_downloadable(headers: &HeaderMap) -> bool {
    let mime = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let attachment = headers
        .get(header::CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().contains("attachment"));
    let text = mime.is_empty()
        || mime.contains("html")
        || mime.contains("json")
        || mime.starts_with("text/")
        || mime.contains("javascript");
    !crate::expect::error_document(headers) && (attachment || !text)
}

pub(crate) fn read_text(response: Response) -> Result<String, Error> {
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
    pub(crate) fn new(api: &'a A, cancel: Option<&'a CancelToken>) -> Self {
        Self {
            api,
            cookies: Vec::new(),
            cancel,
        }
    }

    pub(crate) fn check(&self) -> Result<(), Error> {
        if self.cancel.is_some_and(CancelToken::is_cancelled) {
            return Err(Error::Cancelled);
        }
        Ok(())
    }

    pub(crate) fn cookie(&self) -> Option<HeaderValue> {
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

    pub(crate) fn get(&mut self, start: &Url, headers: &HeaderMap) -> Result<Page, Error> {
        self.request(start, headers, None, None)
    }

    pub(crate) fn get_with_referer(
        &mut self,
        start: &Url,
        headers: &HeaderMap,
        referer: Option<&str>,
    ) -> Result<Page, Error> {
        self.request(start, headers, None, referer)
    }

    pub(crate) fn post_empty(&mut self, start: &Url, headers: &HeaderMap) -> Result<Page, Error> {
        self.request(start, headers, Some(String::new()), None)
    }

    pub(crate) fn probe_redirect(&mut self, start: &Url) -> Result<(u16, Option<Url>), Error> {
        self.check()?;
        let response = self
            .api
            .get(
                start,
                &default_headers(),
                self.cookie()
                    .filter(|_| start.host_str() == Some("drive.google.com")),
                None,
            )
            .map_err(|_| Error::Request)?;
        if start.host_str() == Some("drive.google.com") {
            self.absorb(response.headers());
        }
        if let Some(seconds) = crate::retry::response_delay(&response) {
            return Err(Error::RateLimited(seconds));
        }
        let status = response.status();
        let next = redirect(status, response.headers(), start).transpose()?;
        Ok((status.as_u16(), next))
    }

    fn request(
        &mut self,
        start: &Url,
        headers: &HeaderMap,
        mut post: Option<String>,
        referer: Option<&str>,
    ) -> Result<Page, Error> {
        let mut url = start.clone();
        for _ in 0..=MAX_REDIRECTS {
            self.check()?;
            let host = url.host_str().unwrap_or_default();
            if is_account_host(host) {
                return Err(Error::Private);
            }
            if url.scheme() != "https" || !is_google_host(host) {
                return Err(Error::Invalid);
            }
            let response = match post.take() {
                Some(body) => self.api.post(
                    &url,
                    headers,
                    body,
                    self.cookie()
                        .filter(|_| url.host_str() == Some("drive.google.com")),
                ),
                None => self.api.get(
                    &url,
                    headers,
                    self.cookie()
                        .filter(|_| url.host_str() == Some("drive.google.com")),
                    referer,
                ),
            }
            .map_err(|_| Error::Request)?;
            if url.host_str() == Some("drive.google.com") {
                self.absorb(response.headers());
            }
            if let Some(seconds) = crate::retry::response_delay(&response) {
                return Err(Error::RateLimited(seconds));
            }
            if let Some(next) = redirect(response.status(), response.headers(), &url) {
                url = next?;
                continue;
            }
            let status = response.status().as_u16();
            let resp_headers = response.headers().clone();
            let downloadable = is_downloadable(&resp_headers) && response.status().is_success();
            if downloadable {
                return Ok(Page {
                    url,
                    status,
                    body: String::new(),
                });
            }
            let body = read_text(response)?;
            return Ok(Page { url, status, body });
        }
        Err(Error::Invalid)
    }
}

pub(crate) fn default_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::ACCEPT_LANGUAGE,
        HeaderValue::from_static("en-gb, en;q=0.9"),
    );
    headers
}
