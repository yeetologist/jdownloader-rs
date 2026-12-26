use super::{
    Content, Error, Flavor, KATFILE, LULUSTREAM, Link, MY3CLOUD, Site, UPLOADRAR, UrlKind, dood,
    link, page, same_site,
};
use crate::{
    hostweb::{self, Api, CookieJar, Method, Net, Page, Scope, Session},
    probe::Response,
};
use http::{HeaderMap, StatusCode, header};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use std::{
    io,
    sync::{Arc, Mutex},
};

const MAX_WAIT: u64 = 600;
const OFFICIAL_EXTRA_WAIT: u64 = 5;
const MEDIA_REDIRECTS: usize = 5;
const DOWNLOAD2_ROUNDS: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    pub quality: char,
    pub resolution: Option<String>,
    pub size_text: Option<String>,
    pub size: Option<u64>,
    pub(super) path: String,
}

impl Variant {
    #[must_use]
    pub fn label(&self) -> String {
        let word = match self.quality {
            'l' => "low",
            'n' => "normal",
            'h' => "high",
            'o' => "original",
            _ => "download",
        };
        match &self.resolution {
            Some(res) => format!("{word} {res}"),
            None => word.to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub exact: bool,
    pub available: bool,
    pub name: Option<String>,
    pub size: Option<u64>,
    pub variants: Vec<Variant>,
    pub restriction: Option<Error>,
}

impl Info {
    #[must_use]
    pub fn variant_size(&self) -> Option<u64> {
        page::best(&self.variants)?.size
    }

    #[must_use]
    pub fn variant(&self) -> Option<String> {
        page::best(&self.variants).map(Variant::label)
    }
}

fn uploadrar_host(host: &str) -> bool {
    same_site(&UPLOADRAR, host)
}

fn katfile_host(host: &str) -> bool {
    same_site(&KATFILE, host)
}

fn lulustream_host(host: &str) -> bool {
    same_site(&LULUSTREAM, host)
}

fn my3cloud_host(host: &str) -> bool {
    same_site(&MY3CLOUD, host)
}

pub(super) fn hosts(site: &Site) -> fn(&str) -> bool {
    match site.flavor {
        Flavor::Generic => super::sites::catalog_hosts(site.host),
        Flavor::Uploadrar => uploadrar_host,
        Flavor::Katfile => katfile_host,
        Flavor::Lulustream => lulustream_host,
        Flavor::Dood => my3cloud_host,
    }
}

pub(super) fn scope(site: &Site) -> Scope {
    Scope {
        label: site.name,
        loopback_var: super::LOOPBACK_VAR,
        media: hosts(site),
        plain_media: false,
    }
}

pub(super) fn session<'a, A: Api + ?Sized>(
    api: &'a A,
    site: &Site,
    cancel: Option<&'a CancelToken>,
) -> Session<'a, A> {
    let mut session = Session::new(api, cancel, hosts(site));
    session.seed_domain(site.host, "lang", "english");
    session
}

fn landing_url(link: &Link) -> Result<Url, Error> {
    if link.site.flavor == Flavor::Generic {
        return link.content().ok_or(Error::Invalid);
    }
    match link.kind {
        UrlKind::Normal | UrlKind::Short => link.content(),
        UrlKind::File | UrlKind::Embed => link.at(&format!("/{}", link.fuid)),
        UrlKind::Official | UrlKind::EmbedE => link.at(&format!("/d/{}", link.fuid)),
    }
    .ok_or(Error::Invalid)
}

fn short_target(link: &Link, page: &Page) -> Result<Link, Error> {
    let found = link_of(&page.url)
        .filter(|l| l.kind != UrlKind::Short)
        .map(|l| l.fuid)
        .or_else(|| page::f1_id(&page.body));
    let fuid = found
        .filter(|id| id.len() == 12 && id.bytes().all(|b| b.is_ascii_alphanumeric()))
        .ok_or(Error::Missing)?;
    let url = link.at(&format!("/{fuid}")).ok_or(Error::Invalid)?;
    link_of(&url).ok_or(Error::Invalid)
}

fn link_of(url: &Url) -> Option<Link> {
    link(url)
}

pub(super) fn landing<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    link: &Link,
) -> Result<(Link, Page), Error> {
    let page = session.page(Method::Get, &landing_url(link)?)?;
    if page.downloadable {
        return Ok((link.clone(), page));
    }
    if page::challenge(&page.body) {
        return Err(Error::Captcha);
    }
    let resolved = if link.kind == UrlKind::Short {
        if page::offline(link.site, page.status, &page.body) {
            return Err(Error::Missing);
        }
        short_target(link, &page)?
    } else {
        link.clone()
    };
    if page::offline(link.site, page.status, &page.body) {
        return Err(Error::Missing);
    }
    if page.status >= 400 {
        page::check_errors(link.site, page.status, page.url.as_str(), &page.body)?;
    }
    Ok((resolved, page))
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    let site = link(url).ok_or(Error::Page)?.site;
    check_with(&Net::new(scope(site))?, url, cancel)
}

pub(crate) fn check_with(
    api: &(impl Api + ?Sized),
    url: &Url,
    cancel: &CancelToken,
) -> Result<Info, Error> {
    let start = link(url).ok_or(Error::Page)?;
    let site = start.site;
    let mut session = session(api, site, Some(cancel));
    if site.content == Content::DoodVideo {
        return dood::check(&mut session, &start);
    }
    let (link, page) = landing(&mut session, &start)?;
    if page.downloadable {
        return Ok(Info {
            exact: false,
            available: true,
            name: leaf(&page.url).or_else(|| Some(link.fallback_name())),
            size: None,
            variants: Vec::new(),
            restriction: None,
        });
    }
    let restriction = if page::premium_only(site, page.url.as_str(), &page.body) {
        Some(Error::Premium)
    } else if page::captcha(site, &page.body, &page.body) {
        Some(Error::Captcha)
    } else if page::password(&page.body) {
        Some(Error::Password)
    } else {
        None
    };
    let mut variants = page::variants(&page.body);
    let rough = page::best(&variants).and_then(|v| v.size_text.clone());
    if site.flavor == Flavor::Lulustream
        && variants.is_empty()
        && restriction.is_none()
        && link.kind != UrlKind::Official
    {
        let listing = session.page(
            Method::Get,
            &link
                .at(&format!("/d/{}", link.fuid))
                .ok_or(Error::Invalid)?,
        )?;
        page::check_errors(site, listing.status, listing.url.as_str(), &listing.body)?;
        variants = page::variants(&listing.body);
    }
    let scan = page::scan_info(site, &page.body, &link.fuid, rough);
    let mut name = scan.name.clone();
    if matches!(restriction, None | Some(Error::Premium))
        && site.abuse_name
        && name.as_deref().is_none_or(page::truncated)
    {
        name = abuse(&mut session, &link, &page.url)?.or(name);
    }
    let name = name
        .and_then(|n| page::clean_name(site, &n))
        .or_else(|| Some(link.fallback_name()));
    Ok(Info {
        exact: scan.exact,
        available: true,
        name,
        size: scan.size_text.as_deref().and_then(page::parse_size),
        variants,
        restriction,
    })
}

fn abuse<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    link: &Link,
    at: &Url,
) -> Result<Option<String>, Error> {
    let host = if link.site.flavor == Flavor::Uploadrar {
        link.site.host.to_owned()
    } else {
        at.host_str().unwrap_or(link.site.host).to_owned()
    };
    let url = Url::parse(&format!("https://{host}/?op=report_file&id={}", link.fuid))
        .map_err(|_| Error::Invalid)?;
    let prev = session.last_url().cloned();
    let res = session.page(Method::Get, &url);
    session.set_last_url(prev);
    let page = match res {
        Ok(page) => page,
        Err(hostweb::Fault::Cancelled) => return Err(Error::Cancelled),
        Err(hostweb::Fault::Delayed(s)) => return Err(Error::RateLimited(s)),
        Err(_) => return Ok(None),
    };
    if page::challenge(&page.body) {
        return Err(Error::Captcha);
    }
    if page::abuse_missing(&page.body) {
        return Err(Error::Missing);
    }
    Ok(page::abuse_name(link.site, &page.body))
}

fn leaf(url: &Url) -> Option<String> {
    url.path_segments()?
        .next_back()
        .and_then(crate::hostweb::text::url_name)
}

#[derive(Clone)]
pub(super) struct Live {
    pub(super) media: Url,
    pub(super) cookies: CookieJar,
    pub(super) referer: Option<String>,
}

#[derive(Clone)]
pub struct File {
    cancel: CancelToken,
    link: Link,
    name: Option<String>,
    variant: Option<String>,
    pub(super) current: Arc<Mutex<Live>>,
}

impl std::fmt::Debug for File {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("File")
            .field("site", &self.link.site.name)
            .field("id", &self.link.fuid)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

struct Resolved {
    media: Url,
    name: Option<String>,
    variant: Option<String>,
    referer: Option<String>,
    cookies: CookieJar,
}

pub(super) fn cap_wait<A: Api + ?Sized>(
    session: &Session<'_, A>,
    seconds: u64,
) -> Result<(), Error> {
    if seconds > MAX_WAIT {
        return Err(Error::RateLimited(seconds));
    }
    Ok(session.pause(seconds)?)
}

fn submit<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    form: &page::FormData,
    base: &Url,
) -> Result<(Page, Url), Error> {
    let action = match form.action.as_deref().filter(|a| !a.trim().is_empty()) {
        Some(a) => base.join(a).map_err(|_| Error::Invalid)?,
        None => base.clone(),
    };
    let page = session.page(Method::Post(form.body()), &action)?;
    Ok((page, action))
}

fn media_url(site: &Site, raw: &str, base: &Url) -> Result<Url, Error> {
    let url = base.join(raw).map_err(|_| Error::Invalid)?;
    let ok = url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some_and(|h| same_site(site, h));
    if ok { Ok(url) } else { Err(Error::Unsupported) }
}

fn posted(site: &Site, page: &Page, action: &Url) -> Result<Option<Url>, Error> {
    if !page.downloadable {
        return Ok(None);
    }
    if page.url == *action {
        return Err(Error::Unsupported);
    }
    media_url(site, page.url.as_str(), action).map(Some)
}

fn file_flow<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    link: &Link,
    mut page: Page,
) -> Result<Url, Error> {
    let site = link.site;
    if let Some(raw) = page::dllink(site, &page.body, page.url.as_str()) {
        return media_url(site, &raw, &page.url);
    }
    if let Some(form) = page::download1(site, &page.body, page.url.as_str()) {
        if !site.skips_wait()
            && let Some(seconds) = page::wait_seconds(site, &page.body)
        {
            cap_wait(session, seconds)?;
        }
        let (next, action) = submit(session, &form, &page.url)?;
        if let Some(media) = posted(site, &next, &action)? {
            return Ok(media);
        }
        page::check_errors(site, next.status, next.url.as_str(), &next.body)?;
        if let Some(raw) = page::dllink(site, &next.body, next.url.as_str()) {
            return media_url(site, &raw, &next.url);
        }
        page = next;
    }
    download2(session, link, page)
}

fn download2<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    link: &Link,
    mut page: Page,
) -> Result<Url, Error> {
    let site = link.site;
    for _ in 0..DOWNLOAD2_ROUNDS {
        let Some(form) = page::download2(site, &page.body) else {
            break;
        };
        if page::password(&page.body) {
            return Err(Error::Password);
        }
        if page::captcha(site, &form.html, &page.body) {
            return Err(Error::Captcha);
        }
        if !site.skips_wait()
            && let Some(seconds) = page::wait_seconds(site, &page.body)
        {
            cap_wait(session, seconds)?;
        }
        let (next, action) = submit(session, &form, &page.url)?;
        if let Some(media) = posted(site, &next, &action)? {
            return Ok(media);
        }
        page::check_errors(site, next.status, next.url.as_str(), &next.body)?;
        if page::password(&next.body) {
            return Err(Error::Password);
        }
        if page::captcha(site, &next.body, &next.body) {
            return Err(Error::Captcha);
        }
        if let Some(raw) = page::dllink(site, &next.body, next.url.as_str()) {
            return media_url(site, &raw, &next.url);
        }
        page = next;
    }
    page::check_errors(site, page.status, page.url.as_str(), &page.body)?;
    if let Some(error) = page::server_error(&page.body) {
        return Err(error);
    }
    Err(page::last_resort(&page.body))
}

fn official_flow<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    link: &Link,
    landing: &Page,
) -> Result<(Url, Option<String>, String), Error> {
    let site = link.site;
    let (variants, listing_url) =
        if link_of(&landing.url).is_some_and(|l| l.kind == UrlKind::Official) {
            (page::variants(&landing.body), landing.url.clone())
        } else {
            let url = link
                .at(&format!("/d/{}", link.fuid))
                .ok_or(Error::Invalid)?;
            let listing = session.page(Method::Get, &url)?;
            page::check_errors(site, listing.status, listing.url.as_str(), &listing.body)?;
            (page::variants(&listing.body), listing.url)
        };
    let chosen = page::best(&variants).ok_or(Error::Unsupported)?;
    let url = link.at(&chosen.path).ok_or(Error::Invalid)?;
    let mut page = session.page(Method::Get, &url)?;
    page::check_errors(site, page.status, page.url.as_str(), &page.body)?;
    if let Some(form) = page::official_form(&page.body) {
        if page::captcha(site, &form.html, &page.body) {
            return Err(Error::Captcha);
        }
        cap_wait(
            session,
            OFFICIAL_EXTRA_WAIT.max(page::wait_seconds(site, &page.body).unwrap_or(0)),
        )?;
        let (next, action) = submit(session, &form, &page.url)?;
        if let Some(media) = posted(site, &next, &action)? {
            return Ok((media, Some(chosen.label()), listing_url.as_str().to_owned()));
        }
        page::check_errors(site, next.status, next.url.as_str(), &next.body)?;
        page = next;
    }
    match page::dllink(site, &page.body, page.url.as_str()) {
        Some(raw) => Ok((
            media_url(site, &raw, &page.url)?,
            Some(chosen.label()),
            listing_url.as_str().to_owned(),
        )),
        None => Err(page::last_resort(&page.body)),
    }
}

fn resolve(
    api: &(impl Api + ?Sized),
    start: &Link,
    cancel: &CancelToken,
) -> Result<Resolved, Error> {
    let site = start.site;
    let mut session = session(api, site, Some(cancel));
    if site.content == Content::DoodVideo {
        let (media, name, referer) = dood::resolve(&mut session, start)?;
        return Ok(Resolved {
            media,
            name,
            variant: None,
            referer,
            cookies: session.cookies(),
        });
    }
    let (link, page) = landing(&mut session, start)?;
    if page.downloadable {
        return Ok(Resolved {
            name: leaf(&page.url),
            media: media_url(site, page.url.as_str(), &page.url)?,
            variant: None,
            referer: session.last_url().map(|u| u.as_str().to_owned()),
            cookies: session.cookies(),
        });
    }
    let scan = page::scan_info(site, &page.body, &link.fuid, None);
    let mut name = scan
        .name
        .filter(|n| !page::truncated(n))
        .and_then(|n| page::clean_name(site, &n));
    page::check_errors(site, page.status, page.url.as_str(), &page.body)?;
    if page::password(&page.body) {
        return Err(Error::Password);
    }
    if page::captcha(site, &page.body, &page.body) {
        return Err(Error::Captcha);
    }
    if site.abuse_name && name.is_none() {
        name = abuse(&mut session, &link, &page.url)?.and_then(|n| page::clean_name(site, &n));
    }
    let (media, variant, referer) = if site.flavor == Flavor::Lulustream
        || (site.video() && !page::variants(&page.body).is_empty())
    {
        let (media, variant, referer) = official_flow(&mut session, &link, &page)?;
        (media, variant, Some(referer))
    } else {
        let media = file_flow(&mut session, &link, page)?;
        let referer = session.last_url().map(|u| u.as_str().to_owned());
        (media, None, referer)
    };
    Ok(Resolved {
        name: name.or_else(|| leaf(&media)),
        media,
        variant,
        referer,
        cookies: session.cookies(),
    })
}

impl File {
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        let site = link(url).ok_or(Error::Page)?.site;
        Self::open(&Net::new(scope(site))?, url, cancel)
    }

    pub(crate) fn open(
        api: &(impl Api + ?Sized),
        url: &Url,
        cancel: &CancelToken,
    ) -> Result<Self, Error> {
        let start = link(url).ok_or(Error::Page)?;
        let resolved = resolve(api, &start, cancel)?;
        Ok(Self {
            cancel: cancel.clone(),
            link: start,
            name: resolved.name,
            variant: resolved.variant,
            current: Arc::new(Mutex::new(Live {
                media: resolved.media,
                cookies: resolved.cookies,
                referer: resolved.referer,
            })),
        })
    }

    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    #[must_use]
    pub fn variant(&self) -> Option<&str> {
        self.variant.as_deref()
    }

    #[must_use]
    pub fn site(&self) -> &'static Site {
        self.link.site
    }

    #[must_use]
    pub fn id(&self) -> String {
        format!("{}://{}", self.link.site.host, self.link.fuid)
    }

    #[must_use]
    pub fn resumable(&self) -> bool {
        self.link.site.resumable
    }

    #[must_use]
    pub fn max_chunks(&self, requested: usize) -> usize {
        let cap = if self.link.site.resumable {
            self.link.site.max_chunks
        } else {
            1
        };
        requested.clamp(1, cap)
    }

    pub fn get(
        &self,
        client: &crate::transport::Client,
        headers: &HeaderMap,
    ) -> io::Result<Response> {
        self.fetch(
            &Net::with_client(client.clone(), scope(self.link.site)),
            headers,
        )
    }

    pub(crate) fn fetch(
        &self,
        api: &(impl Api + ?Sized),
        headers: &HeaderMap,
    ) -> io::Result<Response> {
        let failed = io::Error::other;
        let mut base_headers = headers.clone();
        if !self.link.site.resumable {
            base_headers.remove(header::RANGE);
            base_headers.remove(header::IF_RANGE);
        }
        if !base_headers.contains_key(header::ACCEPT_ENCODING) {
            base_headers.insert(
                header::ACCEPT_ENCODING,
                http::HeaderValue::from_static("identity"),
            );
        }
        let caller_referer = base_headers.contains_key(header::REFERER);
        let mut renewed = false;
        loop {
            let mut live = self
                .current
                .lock()
                .map_err(|_| failed(Error::Request))?
                .clone();
            let mut req_headers = base_headers.clone();
            if !caller_referer
                && let Some(referer) = &live.referer
                && let Ok(val) = http::HeaderValue::from_str(referer)
            {
                req_headers.insert(header::REFERER, val);
            }
            let response = media(
                api,
                self.link.site,
                &live.media,
                &req_headers,
                &mut live.cookies,
            )?;
            let error = match usable(response) {
                Ok(response) => {
                    let mut guard = self.current.lock().map_err(|_| failed(Error::Request))?;
                    if guard.media == live.media {
                        guard.cookies = live.cookies;
                    }
                    return Ok(response);
                }
                Err(error) => error,
            };
            if renewed || matches!(error, Error::RateLimited(_)) {
                return Err(failed(error));
            }
            renewed = true;
            let fresh = resolve(api, &self.link, &self.cancel).map_err(failed)?;
            if fresh.variant != self.variant {
                return Err(failed(Error::Unsupported));
            }
            *self.current.lock().map_err(|_| failed(Error::Request))? = Live {
                media: fresh.media,
                cookies: fresh.cookies,
                referer: fresh.referer,
            };
        }
    }
}

fn media(
    api: &(impl Api + ?Sized),
    site: &Site,
    start: &Url,
    headers: &HeaderMap,
    cookies: &mut CookieJar,
) -> io::Result<Response> {
    let mut url = start.clone();
    for _ in 0..=MEDIA_REDIRECTS {
        if url.scheme() != "https" || !url.host_str().is_some_and(|h| same_site(site, h)) {
            return Err(io::Error::other(Error::Unsupported));
        }
        let response = api.get(&url, headers, cookies.header_for(&url))?;
        cookies.absorb(&url, response.headers());
        if let Some(secs) = crate::retry::response_delay(&response) {
            return Err(io::Error::other(Error::RateLimited(secs)));
        }
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            return Err(io::Error::other(Error::RateLimited(300)));
        }
        match hostweb::redirect(response.status(), response.headers(), &url) {
            Some(next) => url = next.map_err(|f| io::Error::other(Error::from(f)))?,
            None => return Ok(response),
        }
    }
    Err(io::Error::other(Error::Invalid))
}

fn usable(response: Response) -> Result<Response, Error> {
    let status = response.status();
    if status == StatusCode::TOO_MANY_REQUESTS {
        return Err(Error::RateLimited(300));
    }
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
    if crate::expect::error_document(response.headers()) || !attachment && mime.starts_with("text/")
    {
        let body = hostweb::read_text(response).unwrap_or_default();
        return Err(page::server_error(body.trim()).unwrap_or(Error::Unavailable(300)));
    }
    Ok(response)
}
