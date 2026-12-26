pub(crate) mod text;

#[cfg(test)]
pub(crate) mod fixture;

use crate::{probe::Response, transport::Client};
use http::{HeaderMap, HeaderValue, StatusCode, header};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use std::{io::Read, time::Duration};

pub(crate) const UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:128.0) Gecko/20100101 Firefox/128.0";
const LIMIT: u64 = 4 << 20;
const MAX_REDIRECTS: usize = 5;
const MAX_COOKIES: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fault {
    Invalid,
    Delayed(u64),
    Request,
    Cancelled,
}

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

#[derive(Clone, Copy)]
pub(crate) struct Scope {
    pub label: &'static str,
    pub loopback_var: &'static str,
    pub media: fn(&str) -> bool,
    pub plain_media: bool,
}

#[derive(Clone)]
pub(crate) struct Net {
    client: Client,
    loopback: Option<u16>,
    scope: Scope,
}

fn loopback(var: &str) -> Option<u16> {
    std::env::var(var)
        .ok()
        .and_then(|p| p.parse::<u16>().ok())
        .filter(|p| *p != 0)
}

impl Net {
    pub(crate) fn new(scope: Scope) -> Result<Self, Fault> {
        Ok(Self::with_client(
            Client::new().map_err(|_| Fault::Request)?,
            scope,
        ))
    }

    pub(crate) fn with_client(client: Client, scope: Scope) -> Self {
        Self {
            client,
            loopback: loopback(scope.loopback_var),
            scope,
        }
    }

    fn target(&self, url: &Url) -> std::io::Result<String> {
        let host = url.host_str().unwrap_or_default();
        let plain = self.scope.plain_media && url.scheme() == "http";
        if !(url.scheme() == "https" || plain)
            || !(self.scope.media)(host)
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(std::io::Error::other(format!(
                "{} URL rejected",
                self.scope.label
            )));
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
        let mut clean = headers.clone();
        let referer = clean
            .remove(header::REFERER)
            .and_then(|v| v.to_str().ok().map(str::to_owned));
        self.client.get_as(
            &self.target(url)?,
            &clean,
            cookie,
            referer.as_deref(),
            Some(UA),
        )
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

pub(crate) struct Page {
    pub url: Url,
    pub status: u16,
    pub body: String,
    pub html: bool,
    pub downloadable: bool,
}

pub(crate) enum Method {
    Get,
    Post(String),
}

pub(crate) struct Session<'a, A: Api + ?Sized> {
    pub api: &'a A,
    cookies: Vec<(String, String)>,
    cookie_origin: Option<String>,
    cancel: Option<&'a CancelToken>,
    pages: fn(&str) -> bool,
}

pub(crate) fn redirect(
    status: StatusCode,
    headers: &HeaderMap,
    base: &Url,
) -> Option<Result<Url, Fault>> {
    if !status.is_redirection() {
        return None;
    }
    let location = headers.get(header::LOCATION).and_then(|v| v.to_str().ok());
    Some(
        location
            .and_then(|l| base.join(l).ok())
            .ok_or(Fault::Invalid),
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
    (
        html,
        !html && (!text || attachment && !mime.contains("json")),
    )
}

pub(crate) fn read_text(response: Response) -> Result<String, Fault> {
    let mut bytes = Vec::new();
    response
        .into_body()
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Fault::Request)?;
    if bytes.len() as u64 > LIMIT {
        return Err(Fault::Invalid);
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

impl<'a, A: Api + ?Sized> Session<'a, A> {
    pub(crate) fn new(
        api: &'a A,
        cancel: Option<&'a CancelToken>,
        pages: fn(&str) -> bool,
    ) -> Self {
        Self {
            api,
            cookies: Vec::new(),
            cookie_origin: None,
            cancel,
            pages,
        }
    }

    pub(crate) fn check(&self) -> Result<(), Fault> {
        if self.cancel.is_some_and(CancelToken::is_cancelled) {
            return Err(Fault::Cancelled);
        }
        Ok(())
    }

    pub(crate) fn pause(&self, seconds: u64) -> Result<(), Fault> {
        for _ in 0..seconds.saturating_mul(4) {
            self.check()?;
            self.api.pause(Duration::from_millis(250));
        }
        self.check()
    }

    pub(crate) fn seed(&mut self, name: &str, value: &str) {
        self.cookies.retain(|(k, _)| k != name);
        self.cookies.push((name.to_owned(), value.to_owned()));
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

    fn scope_cookies(&mut self, url: &Url) {
        if self.cookie_origin.is_some() && self.cookie_origin.as_deref() != url.host_str() {
            self.cookies.clear();
        }
        self.cookie_origin = url.host_str().map(str::to_owned);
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

    pub(crate) fn page(&mut self, method: Method, start: &Url) -> Result<Page, Fault> {
        let mut url = start.clone();
        let mut method = method;
        for _ in 0..=MAX_REDIRECTS {
            self.check()?;
            self.scope_cookies(&url);
            if url.scheme() != "https"
                || url.port().is_some()
                || !url.username().is_empty()
                || url.password().is_some()
                || !url.host_str().is_some_and(self.pages)
            {
                return Err(Fault::Invalid);
            }
            let response = match &method {
                Method::Get => self.api.get(&url, &HeaderMap::new(), self.cookie()),
                Method::Post(body) => self.api.post(&url, body.clone(), self.cookie()),
            }
            .map_err(|_| Fault::Request)?;
            self.absorb(response.headers());
            if let Some(secs) = crate::retry::response_delay(&response) {
                return Err(Fault::Delayed(secs));
            }
            if response.status() == StatusCode::TOO_MANY_REQUESTS {
                return Err(Fault::Delayed(300));
            }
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
        Err(Fault::Invalid)
    }

    pub(crate) fn get_headers(
        &mut self,
        start: &Url,
        headers: &HeaderMap,
    ) -> Result<Response, Fault> {
        let mut url = start.clone();
        for _ in 0..=MAX_REDIRECTS {
            self.check()?;
            self.scope_cookies(&url);
            if url.scheme() != "https"
                || url.port().is_some()
                || !url.username().is_empty()
                || url.password().is_some()
                || start
                    .host_str()
                    .is_none_or(|host| url.host_str() != Some(host))
            {
                return Err(Fault::Invalid);
            }
            let response = self
                .api
                .get(&url, headers, self.cookie())
                .map_err(|_| Fault::Request)?;
            self.absorb(response.headers());
            if let Some(secs) = crate::retry::response_delay(&response) {
                return Err(Fault::Delayed(secs));
            }
            if response.status() == StatusCode::TOO_MANY_REQUESTS {
                return Err(Fault::Delayed(300));
            }
            if let Some(next) = redirect(response.status(), response.headers(), &url) {
                url = next?;
                continue;
            }
            return Ok(response);
        }
        Err(Fault::Invalid)
    }
}
