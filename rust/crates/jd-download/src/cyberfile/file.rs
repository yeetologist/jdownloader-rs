use super::{
    Error, Passwords, Resource, Site,
    crawl::submit_password,
    net::{self, Api, Method, Net, Page, Session, redirect},
    page, parse, site,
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
    let site = site(url).ok_or(Error::Invalid)?;
    let mut page = super::canonical(url).ok_or(Error::Invalid)?;
    if site.requires_www {
        page.set_host(Some(&format!("www.{}", site.host)))
            .map_err(|_| Error::Invalid)?;
    }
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
    let (id, mut info_url) = origin(url)?;
    let site = site(url).ok_or(Error::Invalid)?;
    let fallback = match parse(url) {
        Some(Resource::File {
            name: Some(name), ..
        }) => name,
        _ => id.clone(),
    };
    if site.info_page {
        info_url.set_path(&format!("/{id}~i"));
    }
    let mut session = net::session(site, api, Some(cancel));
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
    if (site.info_page && !page.url.path().contains("~i")) || page.status == 404 {
        return Err(Error::Missing);
    }
    let (name, bytes) = page::site_info(site.host, &page.body);
    if page::deleted(&page.body) {
        return Err(Error::Missing);
    }
    Ok(Info {
        available: true,
        name: name.or(online.name),
        size: bytes,
    })
}

#[derive(Clone)]
pub struct File {
    site: &'static Site,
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
            site: site(url).ok_or(Error::Invalid)?,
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
        requested.clamp(1, self.site.max_chunks)
    }

    #[must_use]
    pub const fn resumable(&self) -> bool {
        self.site.resumable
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
        let mut headers = headers.clone();
        if !self.resumable() {
            headers.remove(header::RANGE);
            headers.remove(header::IF_RANGE);
        }
        let failed = io::Error::other;
        let mut renewed = false;
        loop {
            let link = self
                .current
                .lock()
                .map_err(|_| failed(Error::Request))?
                .clone();
            let response = media(api, self.site, &link, &headers)?;
            match usable(&response) {
                Ok(()) => return Ok(response),
                Err(error) if renewed => return Err(failed(error)),
                Err(Error::RateLimited(s)) => return Err(failed(Error::RateLimited(s))),
                Err(_) => (),
            }
            renewed = true;
            let fresh = resolve(
                api,
                &self.page,
                &self.page,
                &self.passwords,
                &CancelToken::default(),
            )
            .map_err(failed)?;
            *self.current.lock().map_err(|_| failed(Error::Request))? = fresh.media;
        }
    }
}

fn media(
    api: &(impl Api + ?Sized),
    site: &Site,
    start: &Url,
    headers: &HeaderMap,
) -> io::Result<Response> {
    let mut url = start.clone();
    for _ in 0..=MEDIA_REDIRECTS {
        if !site.media(&url) {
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
    let (path, body) = if super::site_host(base) == Some("imgporn.to") {
        (
            "/ajax/_account_file_details.ajax.php",
            format!("u={internal}"),
        )
    } else {
        ("/account/ajax/file_details", format!("u={internal}&p=true"))
    };
    let url = base.join(path).map_err(|_| Error::Invalid)?;
    let page = session.page(Method::Post(body), &url)?;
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

fn resolve(
    api: &(impl Api + ?Sized),
    page_url: &Url,
    source: &Url,
    passwords: &Passwords,
    cancel: &CancelToken,
) -> Result<Resolved, Error> {
    let site = site(source).ok_or(Error::Invalid)?;
    let mut session = net::session(site, api, Some(cancel));
    let mut page = session.page(Method::Get, page_url)?;
    let mut attempted = false;
    for _ in 0..=MEDIA_REDIRECTS {
        if page.downloadable {
            return Ok(Resolved {
                name: leaf(&page.url),
                media: page.url,
            });
        }
        if page.status == 404 || page::deleted(&page.body) {
            return Err(Error::Missing);
        }
        if let Some(error) =
            page::classify(&page.url, &page.body).or_else(|| page::status_error(page.status))
        {
            return Err(error);
        }
        let internal = page::internal_id(&page.body).map(str::to_owned);
        if let Some(id) = &internal {
            page = unlock_file(&mut session, &page.url, source, id, passwords)?;
            if let Some(error) = page::classify(&page.url, &page.body) {
                return Err(error);
            }
        }
        if page::captcha(&page.body) {
            return Err(Error::Captcha);
        }
        if let Some(form) = page::file_password(&page.body) {
            if attempted {
                return Err(Error::Password);
            }
            attempted = true;
            let pw = passwords.get(source).ok_or(Error::Password)?;
            page = submit_password(&mut session, &page.url, &form, pw)?;
            continue;
        }
        if let Some(seconds) = page::site_wait(site.host, &page.body).filter(|s| *s > 0) {
            if seconds > MAX_WAIT {
                return Err(Error::RateLimited(seconds));
            }
            session.pause(seconds)?;
        }
        let link = page::site_link(site.host, &page.body).or_else(|| {
            let id = internal.as_ref()?;
            page.body
                .contains(&format!("triggerFileDownload({id}"))
                .then(|| format!("/account/direct_download/{id}"))
        });
        if let Some(path) = link.as_deref().filter(|l| {
            page::is_download_link(l)
                || l.starts_with("/account/direct_download/")
                || l.starts_with("/page/direct_download.php?")
        }) {
            let url = page.url.join(path).map_err(|_| Error::Invalid)?;
            if !site.media(&url) {
                return Err(Error::Invalid);
            }
            let media = follow(api, site, &url)?;
            return Ok(Resolved {
                name: leaf(&media),
                media,
            });
        }
        if let Some((method, target)) = page::continue_form(&page.body, &page.url, link.as_deref())?
        {
            page = session.page(method, &target)?;
        } else if let Some(path) = link {
            let target = page.url.join(&path).map_err(|_| Error::Invalid)?;
            page = session.page(Method::Get, &target)?;
        } else if internal.is_none() && !page::is_file_website(&page.body) {
            return Err(Error::Missing);
        } else {
            return Err(page::last_resort(&page.url, &page.body, page.html));
        }
    }
    Err(Error::Unsupported)
}

fn follow(api: &(impl Api + ?Sized), site: &Site, link: &Url) -> Result<Url, Error> {
    if !link.path().starts_with("/account/direct_download/")
        && link.path() != "/page/direct_download.php"
    {
        return Ok(link.clone());
    }
    let mut url = link.clone();
    let mut probe = HeaderMap::new();
    probe.insert(header::RANGE, HeaderValue::from_static("bytes=0-0"));
    for _ in 0..=MEDIA_REDIRECTS {
        if !site.media(&url) {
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
