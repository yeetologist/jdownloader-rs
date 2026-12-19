use super::{Error, HOST, media_host};
use crate::{probe::Response, transport::Client};
use http::{HeaderMap, HeaderValue, StatusCode, header};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use std::{io::Read, sync::OnceLock, time::Duration};

pub(crate) const UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:128.0) Gecko/20100101 Firefox/128.0";
const BODY_LIMIT: u64 = 4 << 20;
const MAX_REDIRECTS: usize = 5;
const MAX_COOKIES: usize = 32;

pub(crate) trait Api: Send + Sync {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
        referer: Option<&str>,
    ) -> std::io::Result<Response>;

    fn pause(&self, wait: Duration, cancel: &CancelToken) -> Result<(), Error> {
        let mut remaining = wait;
        let step = Duration::from_millis(50);
        while !remaining.is_zero() {
            if cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            let chunk = remaining.min(step);
            std::thread::sleep(chunk);
            remaining = remaining.saturating_sub(chunk);
        }
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        Ok(())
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
            || url.password().is_some()
        {
            return Err(std::io::Error::other("RapidGator URL rejected"));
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
        referer: Option<&str>,
    ) -> std::io::Result<Response> {
        self.client
            .get_as(&self.target(url)?, headers, cookie, referer, Some(UA))
    }
}

pub(crate) struct Page {
    pub(crate) status: u16,
    pub(crate) url: Url,
    pub(crate) headers: HeaderMap,
    pub(crate) body: String,
}

pub(crate) enum FetchOutcome {
    Page(Page),
    Download { url: Url, response: Response },
}

pub(crate) struct Session<'a> {
    api: &'a dyn Api,
    cookies: Vec<(String, String)>,
    cancel: Option<&'a CancelToken>,
}

impl<'a> Session<'a> {
    pub(crate) fn new(api: &'a dyn Api, cancel: Option<&'a CancelToken>) -> Self {
        Self {
            api,
            cookies: vec![("lang".to_owned(), "en".to_owned())],
            cancel,
        }
    }

    pub(crate) fn cookie_header(&self) -> Option<HeaderValue> {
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
            let Ok(text) = value.to_str() else { continue };
            let Some((pair, _)) = text.split_once(';').or(Some((text, ""))) else {
                continue;
            };
            let Some((name, val)) = pair.split_once('=') else {
                continue;
            };
            let (name, val) = (name.trim(), val.trim());
            if name.is_empty() {
                continue;
            }
            if val.eq_ignore_ascii_case("deleted") {
                self.cookies.retain(|(k, _)| k != name);
                continue;
            }
            if let Some(existing) = self.cookies.iter_mut().find(|(k, _)| k == name) {
                val.clone_into(&mut existing.1);
            } else if self.cookies.len() < MAX_COOKIES {
                self.cookies.push((name.to_owned(), val.to_owned()));
            }
        }
    }

    pub(crate) fn fetch(
        &mut self,
        url: &Url,
        referer: Option<&str>,
        allow_download: bool,
    ) -> Result<FetchOutcome, Error> {
        let mut current = url.clone();
        let empty = HeaderMap::new();
        for _ in 0..=MAX_REDIRECTS {
            if self.cancel.is_some_and(CancelToken::is_cancelled) {
                return Err(Error::Cancelled);
            }
            let response = self
                .api
                .get(
                    &current,
                    &empty,
                    self.cookie_header()
                        .filter(|_| current.host_str() == Some(HOST)),
                    referer,
                )
                .map_err(|_| Error::Request)?;
            if current.host_str() == Some(HOST) {
                self.absorb(response.headers());
            }
            if let Some(secs) = crate::retry::response_delay(&response) {
                return Err(Error::RateLimited(secs));
            }
            if is_redirect(response.status()) {
                current = redirect(&current, response.headers())?;
                continue;
            }
            if allow_download && looks_downloadable(response.status(), response.headers()) {
                return Ok(FetchOutcome::Download {
                    url: current,
                    response,
                });
            }
            let status = response.status().as_u16();
            let headers = response.headers().clone();
            let body = read_limited(response.into_body(), self.cancel)?;
            return Ok(FetchOutcome::Page(Page {
                status,
                url: current,
                headers,
                body,
            }));
        }
        Err(Error::Request)
    }

    pub(crate) fn page(&mut self, url: &Url, referer: Option<&str>) -> Result<Page, Error> {
        match self.fetch(url, referer, false)? {
            FetchOutcome::Page(page) => Ok(page),
            FetchOutcome::Download { .. } => Err(Error::Page),
        }
    }
}

pub(crate) fn is_redirect(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::MOVED_PERMANENTLY
            | StatusCode::FOUND
            | StatusCode::SEE_OTHER
            | StatusCode::TEMPORARY_REDIRECT
            | StatusCode::PERMANENT_REDIRECT
    )
}

pub(crate) fn redirect(base: &Url, headers: &HeaderMap) -> Result<Url, Error> {
    let location = headers
        .get(header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .ok_or(Error::Invalid)?;
    let next = base.join(location).map_err(|_| Error::Invalid)?;
    let host = next.host_str().unwrap_or_default();
    if next.scheme() != "https"
        || !media_host(host)
        || next.port().is_some()
        || !next.username().is_empty()
        || next.password().is_some()
    {
        return Err(Error::Invalid);
    }
    Ok(next)
}

pub(crate) fn looks_downloadable(status: StatusCode, headers: &HeaderMap) -> bool {
    if crate::expect::error_document(headers)
        || !matches!(status, StatusCode::OK | StatusCode::PARTIAL_CONTENT)
    {
        return false;
    }
    if let Some(disp) = headers
        .get(header::CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        && disp.to_ascii_lowercase().contains("attachment")
    {
        return true;
    }
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if content_type.is_empty() {
        return false;
    }
    let mime = content_type.split(';').next().unwrap_or_default().trim();
    !matches!(
        mime,
        "text/html" | "application/xhtml+xml" | "application/json" | "text/plain"
    )
}

pub(crate) fn read_limited(
    mut reader: Box<dyn Read + Send>,
    cancel: Option<&CancelToken>,
) -> Result<String, Error> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let mut total = 0u64;
    loop {
        if cancel.is_some_and(CancelToken::is_cancelled) {
            return Err(Error::Cancelled);
        }
        let read = reader.read(&mut chunk).map_err(|_| Error::Request)?;
        if read == 0 {
            break;
        }
        total = total.saturating_add(read as u64);
        if total > BODY_LIMIT {
            return Err(Error::Page);
        }
        buf.extend_from_slice(&chunk[..read]);
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

pub(crate) fn relative_host_url(path: &str) -> Result<Url, Error> {
    if !path.starts_with('/') || path.starts_with("//") {
        return Err(Error::Invalid);
    }
    let url = Url::parse(&format!("https://{HOST}{path}")).map_err(|_| Error::Invalid)?;
    if url.host_str() != Some(HOST) || url.port().is_some() || !url.username().is_empty() {
        return Err(Error::Invalid);
    }
    Ok(url)
}

pub(crate) fn retry_after_secs(headers: &HeaderMap) -> Option<u64> {
    crate::retry::retry_seconds(headers)
}
