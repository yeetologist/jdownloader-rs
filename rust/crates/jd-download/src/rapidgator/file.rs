use super::{
    Error, MAX_CHUNKS, content_url,
    net::{
        Api, FetchOutcome, Net, Session, is_redirect, looks_downloadable, redirect,
        relative_host_url,
    },
    page, parse,
};
use crate::{probe::Response, transport::Client};
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use std::{io, time::Duration};

const MAX_INLINE_WAIT_SECS: u64 = 120;
const MEDIA_REDIRECTS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub available: bool,
    pub name: Option<String>,
    pub size: Option<u64>,
    pub size_exact: bool,
    pub md5: Option<String>,
    pub restriction: Option<Error>,
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    check_with(&Net::new()?, url, cancel)
}

pub(crate) fn check_with(api: &impl Api, url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    let parsed = parse(url).ok_or(Error::Unsupported)?;
    let fetch_url = content_url(url).ok_or(Error::Invalid)?;
    let fallback_name = parsed.filename.unwrap_or_else(|| parsed.id.clone());
    let mut session = Session::new(api, Some(cancel));
    match session.fetch(&fetch_url, None, true)? {
        FetchOutcome::Download { response, .. } => {
            let size = response
                .headers()
                .get(header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok());
            let name = page::header_filename(response.headers()).or(Some(fallback_name));
            Ok(Info {
                available: true,
                name,
                size,
                size_exact: size.is_some(),
                md5: None,
                restriction: None,
            })
        }
        FetchOutcome::Page(pg) => {
            if page::check_offline(pg.status, &pg.url, &pg.body, &parsed.id, true) {
                return Err(Error::Missing);
            }
            let meta = page::extract_meta(&pg.body);
            let restriction =
                page::classify_error(pg.status, &pg.url, &pg.headers, &pg.body, &parsed.id, true);
            let available = restriction.is_none();
            Ok(Info {
                available,
                name: meta.name.or(Some(fallback_name)),
                size: meta.size,
                size_exact: false,
                md5: meta.md5,
                restriction,
            })
        }
    }
}

#[derive(Clone)]
pub struct File {
    id: String,
    media: Url,
    name: Option<String>,
    size: Option<u64>,
    size_exact: bool,
    md5: Option<String>,
    cookie: Option<HeaderValue>,
}

impl std::fmt::Debug for File {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("File")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("size_exact", &self.size_exact)
            .finish_non_exhaustive()
    }
}

impl File {
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::open(&Net::new()?, url, cancel)
    }

    pub(crate) fn open(api: &impl Api, url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        let parsed = parse(url).ok_or(Error::Unsupported)?;
        let fetch_url = content_url(url).ok_or(Error::Invalid)?;
        let fallback_name = parsed.filename.unwrap_or_else(|| parsed.id.clone());
        let mut session = Session::new(api, Some(cancel));
        match session.fetch(&fetch_url, None, true)? {
            FetchOutcome::Download {
                url: media,
                response,
            } => {
                let size = response
                    .headers()
                    .get(header::CONTENT_LENGTH)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok());
                let name = page::header_filename(response.headers()).or(Some(fallback_name));
                Ok(Self {
                    id: parsed.id,
                    media,
                    name,
                    size,
                    size_exact: size.is_some(),
                    md5: None,
                    cookie: session.cookie_header(),
                })
            }
            FetchOutcome::Page(pg) => {
                let meta = page::extract_meta(&pg.body);
                if let Some(err) = page::classify_error(
                    pg.status,
                    &pg.url,
                    &pg.headers,
                    &pg.body,
                    &parsed.id,
                    true,
                ) {
                    return Err(err);
                }
                let Some(timer) = page::extract_timer(&pg.body) else {
                    if page::has_captcha(&pg.body) {
                        return Err(Error::Captcha);
                    }
                    return Err(Error::Page);
                };
                if timer.wait_secs > MAX_INLINE_WAIT_SECS {
                    return Err(Error::RateLimited(timer.wait_secs));
                }
                let media =
                    resolve_free_timer(api, &mut session, &fetch_url, &parsed.id, &timer, cancel)?;
                Ok(Self {
                    id: parsed.id,
                    media,
                    name: meta.name.or(Some(fallback_name)),
                    size: meta.size,
                    size_exact: false,
                    md5: meta.md5,
                    cookie: session.cookie_header(),
                })
            }
        }
    }

    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    #[must_use]
    pub const fn size(&self) -> Option<u64> {
        self.size
    }

    #[must_use]
    pub const fn size_exact(&self) -> bool {
        self.size_exact
    }

    #[must_use]
    pub fn md5(&self) -> Option<&str> {
        self.md5.as_deref()
    }

    #[must_use]
    pub fn max_chunks(&self, requested: usize) -> usize {
        requested.clamp(1, MAX_CHUNKS)
    }

    pub fn get(&self, client: &Client, headers: &HeaderMap) -> io::Result<Response> {
        self.get_with(&Net::with_client(client.clone()), headers)
    }

    pub(crate) fn get_with(&self, api: &impl Api, headers: &HeaderMap) -> io::Result<Response> {
        let mut current = self.media.clone();
        for _ in 0..=MEDIA_REDIRECTS {
            let response = api.get(
                &current,
                headers,
                self.cookie
                    .clone()
                    .filter(|_| current.host_str() == Some(super::HOST)),
                None,
            )?;
            if let Some(secs) = crate::retry::response_delay(&response) {
                return Err(io::Error::other(Error::RateLimited(secs)));
            }
            if is_redirect(response.status()) {
                current = redirect(&current, response.headers()).map_err(io::Error::other)?;
                continue;
            }
            if looks_downloadable(response.status(), response.headers()) {
                return Ok(response);
            }
            let status = response.status().as_u16();
            let resp_headers = response.headers().clone();
            let body =
                super::net::read_limited(response.into_body(), None).map_err(io::Error::other)?;
            let err = page::classify_error(status, &current, &resp_headers, &body, &self.id, false)
                .unwrap_or(Error::Page);
            return Err(io::Error::other(err));
        }
        Err(io::Error::other(Error::Request))
    }
}

fn resolve_free_timer(
    api: &impl Api,
    session: &mut Session<'_>,
    page_url: &Url,
    file_id: &str,
    timer: &page::TimerInfo,
    cancel: &CancelToken,
) -> Result<Url, Error> {
    let mut start_url = relative_host_url(&timer.start_url)?;
    start_url.set_query(Some(&format!("fid={}", timer.fid)));
    let referer = Some(page_url.as_str());
    let start_resp = session.page(&start_url, referer)?;
    let start_json: serde_json::Value =
        serde_json::from_str(&start_resp.body).map_err(|_| Error::Page)?;
    let state = start_json
        .get("state")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    if !state.eq_ignore_ascii_case("started") {
        return Err(Error::Unavailable(60));
    }
    let sid = start_json
        .get("sid")
        .and_then(serde_json::Value::as_str)
        .filter(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
        .ok_or(Error::Page)?;
    if timer.wait_secs > 0 {
        api.pause(
            Duration::from_secs(timer.wait_secs.saturating_add(1)),
            cancel,
        )?;
    } else if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    let mut done_url = relative_host_url("/download/AjaxGetDownloadLink")?;
    done_url.set_query(Some(&format!("sid={sid}")));
    let done_resp = session.page(&done_url, referer)?;
    let done_json: serde_json::Value =
        serde_json::from_str(&done_resp.body).map_err(|_| Error::Page)?;
    let done_state = done_json
        .get("state")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    if !done_state.eq_ignore_ascii_case("done") {
        return Err(Error::Unavailable(60));
    }
    let captcha_url = relative_host_url("/download/captcha")?;
    let captcha_page = session.page(&captcha_url, None)?;
    if let Some(err) = page::classify_error(
        captcha_page.status,
        &captcha_page.url,
        &captcha_page.headers,
        &captcha_page.body,
        file_id,
        false,
    ) {
        return Err(err);
    }
    if page::has_captcha(&captcha_page.body) {
        return Err(Error::Captcha);
    }
    page::extract_download_url(&captcha_page.body).ok_or(Error::Page)
}
