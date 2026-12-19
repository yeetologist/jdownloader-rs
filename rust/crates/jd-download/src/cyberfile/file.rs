use super::{
    Error, HOST, MAX_CHUNKS, Passwords, Resource,
    crawl::submit_password,
    media_host,
    net::{self, Api, Method, Net, Page, Session, redirect},
    page, parse,
};
use crate::probe::Response;
use http::{HeaderMap, HeaderValue, StatusCode, header};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use std::{
    io,
    sync::{Arc, Mutex},
};

const MAX_WAIT: u64 = 600;
const MEDIA_REDIRECTS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub available: bool,
    pub name: Option<String>,
    pub size: Option<u64>,
}

fn origin(url: &Url) -> Result<(String, Url), Error> {
    let Some(Resource::File { id, .. }) = parse(url) else {
        return Err(Error::Page);
    };
    let page =
        Url::parse(&format!("https://www.{HOST}{}", url.path())).map_err(|_| Error::Invalid)?;
    Ok((id, page))
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    check_with(&Net::create()?, url, cancel)
}

pub(crate) fn check_with(
    api: &(impl Api + ?Sized),
    url: &Url,
    cancel: &CancelToken,
) -> Result<Info, Error> {
    let (id, _) = origin(url)?;
    let fallback = match parse(url) {
        Some(Resource::File {
            name: Some(name), ..
        }) => name,
        _ => id.clone(),
    };
    let info_url = Url::parse(&format!("https://www.{HOST}/{id}~i")).map_err(|_| Error::Invalid)?;
    let mut session = net::session(api, Some(cancel));
    let online = Info {
        available: true,
        name: Some(fallback),
        size: None,
    };
    let page = match session.page(Method::Get, &info_url).map_err(Error::from) {
        Ok(page) => page,
        Err(Error::Cancelled) => return Err(Error::Cancelled),
        Err(_) => return Ok(online),
    };
    match page::classify(&page.url, &page.body) {
        Some(Error::Missing) => return Err(Error::Missing),
        Some(_) => return Ok(online),
        None => (),
    }
    if !page.url.path().contains("~i") || page.status == 404 {
        return Err(Error::Missing);
    }
    let (name, size) = page::info(&page.body);
    if page::deleted(&page.body) {
        return Err(Error::Missing);
    }
    Ok(Info {
        available: true,
        name: name.or(online.name),
        size,
    })
}

#[derive(Clone)]
pub struct File {
    id: String,
    page: Url,
    name: Option<String>,
    size: Option<u64>,
    passwords: Passwords,
    pub(super) current: Arc<Mutex<Url>>,
}

impl std::fmt::Debug for File {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("File")
            .field("id", &self.id)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

struct Resolved {
    media: Url,
    name: Option<String>,
}

impl File {
    pub fn resolve(url: &Url, passwords: &Passwords, cancel: &CancelToken) -> Result<Self, Error> {
        Self::open(&Net::create()?, url, passwords, cancel)
    }

    pub(crate) fn open(
        api: &(impl Api + ?Sized),
        url: &Url,
        passwords: &Passwords,
        cancel: &CancelToken,
    ) -> Result<Self, Error> {
        let (id, page) = origin(url)?;
        let resolved = resolve(api, &page, url, passwords, cancel)?;
        Ok(Self {
            id,
            page,
            name: resolved.name,
            size: None,
            passwords: passwords.clone(),
            current: Arc::new(Mutex::new(resolved.media)),
        })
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
    pub fn max_chunks(&self, requested: usize) -> usize {
        requested.clamp(1, MAX_CHUNKS)
    }

    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn get(
        &self,
        client: &crate::transport::Client,
        headers: &HeaderMap,
    ) -> io::Result<Response> {
        self.fetch(&Net::with_client(client.clone()), headers)
    }

    pub(crate) fn fetch(
        &self,
        api: &(impl Api + ?Sized),
        headers: &HeaderMap,
    ) -> io::Result<Response> {
        let failed = io::Error::other;
        let mut renewed = false;
        loop {
            let link = self
                .current
                .lock()
                .map_err(|_| failed(Error::Request))?
                .clone();
            let response = media(api, &link, headers)?;
            match usable(&response) {
                Ok(()) => return Ok(response),
                Err(error) if renewed => return Err(failed(error)),
                Err(Error::RateLimited(s)) => return Err(failed(Error::RateLimited(s))),
                Err(_) => (),
            }
            renewed = true;
            let source = Url::parse(&format!("https://{HOST}/{}", self.id))
                .map_err(|_| failed(Error::Invalid))?;
            let fresh = resolve(
                api,
                &self.page,
                &source,
                &self.passwords,
                &CancelToken::default(),
            )
            .map_err(failed)?;
            *self.current.lock().map_err(|_| failed(Error::Request))? = fresh.media;
        }
    }
}

fn media(api: &(impl Api + ?Sized), start: &Url, headers: &HeaderMap) -> io::Result<Response> {
    let mut url = start.clone();
    for _ in 0..=MEDIA_REDIRECTS {
        if url.scheme() != "https" || !url.host_str().is_some_and(media_host) {
            return Err(io::Error::other(Error::Invalid));
        }
        let response = api.get(&url, headers, None)?;
        match redirect(response.status(), response.headers(), &url) {
            Some(next) => url = next.map_err(io::Error::other)?,
            None => return Ok(response),
        }
    }
    Err(io::Error::other(Error::Invalid))
}

fn usable(response: &Response) -> Result<(), Error> {
    let status = response.status();
    if let Some(error) = page::status_error(status.as_u16()) {
        return Err(error);
    }
    if !(status == StatusCode::OK || status == StatusCode::PARTIAL_CONTENT) {
        return Err(Error::Unavailable(300));
    }
    let mime = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let attachment = response.headers().contains_key(header::CONTENT_DISPOSITION);
    if !attachment && (mime.contains("html") || mime.contains("json")) {
        return Err(Error::Fatal);
    }
    Ok(())
}

fn details<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    base: &Url,
    internal: &str,
) -> Result<Page, Error> {
    let url = base
        .join("/account/ajax/file_details")
        .map_err(|_| Error::Invalid)?;
    let page = session.page(Method::Post(format!("u={internal}&p=true")), &url)?;
    if let Some(error) = page::status_error(page.status) {
        return Err(error);
    }
    let value: serde_json::Value = serde_json::from_str(&page.body).map_err(|_| Error::Invalid)?;
    let html = value
        .get("html")
        .and_then(serde_json::Value::as_str)
        .ok_or(Error::Invalid)?;
    Ok(Page {
        url: page.url,
        status: page.status,
        body: html.to_owned(),
        html: true,
        downloadable: false,
    })
}

fn unlock_file<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    base: &Url,
    source: &Url,
    internal: &str,
    passwords: &Passwords,
) -> Result<Page, Error> {
    let first = details(session, base, internal)?;
    let Some(form) = page::password_form(&first.body, false) else {
        return Ok(first);
    };
    let password = passwords.get(source).ok_or(Error::Password)?;
    let reply = submit_password(session, &first.url, &form, password)?;
    let value: serde_json::Value = serde_json::from_str(&reply.body).map_err(|_| Error::Invalid)?;
    if value.get("success").and_then(serde_json::Value::as_bool) != Some(true) {
        return Err(Error::Password);
    }
    let unlocked = details(session, base, internal)?;
    if page::password_form(&unlocked.body, false).is_some() {
        return Err(Error::Password);
    }
    Ok(unlocked)
}

fn landing<A: Api + ?Sized>(session: &mut Session<'_, A>, page_url: &Url) -> Result<Page, Error> {
    let page = session.page(Method::Get, page_url)?;
    if page.downloadable {
        return Ok(page);
    }
    if let Some(error) = page::classify(&page.url, &page.body) {
        return Err(error);
    }
    let downloadable =
        page::continue_link(&page.body).is_some() || page::internal_id(&page.body).is_some();
    let error_page =
        page.url.as_str().contains("/error.html") || page.url.as_str().contains("/index.html");
    if page::password_form(&page.body, true).is_none()
        && (!page::is_file_website(&page.body) || error_page || page.status == 404)
        && !downloadable
    {
        return Err(Error::Missing);
    }
    Ok(page)
}

fn resolve(
    api: &(impl Api + ?Sized),
    page_url: &Url,
    source: &Url,
    passwords: &Passwords,
    cancel: &CancelToken,
) -> Result<Resolved, Error> {
    let mut session = net::session(api, Some(cancel));
    let page = landing(&mut session, page_url)?;
    if page.downloadable {
        return Ok(Resolved {
            name: leaf(&page.url),
            media: page.url,
        });
    }
    if page::internal_id(&page.body).is_none() && page::captcha(&page.body) {
        return Err(Error::Captcha);
    }
    let Some(internal) = page::internal_id(&page.body).map(str::to_owned) else {
        return Err(page::last_resort(&page.url, &page.body, page.html));
    };
    let detail = unlock_file(&mut session, &page.url, source, &internal, passwords)?;
    let link = match page::continue_link(&detail.body) {
        Some(link) if page::is_download_link(&link) => {
            page.url.join(&link).map_err(|_| Error::Invalid)?
        }
        Some(_) => {
            return Err(if page::captcha(&detail.body) {
                Error::Captcha
            } else {
                Error::Unsupported
            });
        }
        None if detail
            .body
            .contains(&format!("triggerFileDownload({internal}")) =>
        {
            page.url
                .join(&format!("/account/direct_download/{internal}"))
                .map_err(|_| Error::Invalid)?
        }
        None if page::captcha(&detail.body) => return Err(Error::Captcha),
        None => return Err(page::last_resort(&detail.url, &detail.body, true)),
    };
    if let Some(seconds) = page::wait_seconds(&detail.body).filter(|s| *s > 0) {
        if seconds > MAX_WAIT {
            return Err(Error::RateLimited(seconds));
        }
        session.pause(seconds)?;
    }
    if link.scheme() != "https" || !link.host_str().is_some_and(media_host) {
        return Err(Error::Invalid);
    }
    let media = follow(api, &link)?;
    Ok(Resolved {
        name: leaf(&media),
        media,
    })
}

fn follow(api: &(impl Api + ?Sized), link: &Url) -> Result<Url, Error> {
    if !link.path().starts_with("/account/direct_download/") {
        return Ok(link.clone());
    }
    let mut url = link.clone();
    let mut probe = HeaderMap::new();
    probe.insert(header::RANGE, HeaderValue::from_static("bytes=0-0"));
    for _ in 0..=MEDIA_REDIRECTS {
        if url.scheme() != "https" || !url.host_str().is_some_and(media_host) {
            return Err(Error::Invalid);
        }
        let response = api.get(&url, &probe, None).map_err(|_| Error::Request)?;
        if let Some(next) = redirect(response.status(), response.headers(), &url) {
            url = next?;
        } else {
            usable(&response)?;
            return Ok(url);
        }
    }
    Err(Error::Invalid)
}

fn leaf(url: &Url) -> Option<String> {
    url.path_segments()?.next_back().and_then(page::url_name)
}
