mod audio;
mod extract;
mod links;
#[cfg(test)]
mod tests;

use crate::{
    hostweb::{
        self, Api, CookieJar, Fault, Method, Net, Page, Scope, Session,
        text::{decode, first, rx, safe_component},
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
use std::io;

pub const LOOPBACK_VAR: &str = "JD_HOSTS_IMAGE_AUDIO_LOOPBACK_PORT";
pub const MAX_CHUNKS: usize = crate::providers::DIRECT_MAX_CHUNKS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Invalid host response or URL")]
    Invalid,
    #[error("File not found")]
    Missing,
    #[error("Account or password required")]
    Private,
    #[error("Geographic restriction")]
    GeoBlocked,
    #[error("Browser verification required")]
    Captcha,
    #[error("Request failed")]
    Request,
    #[error("Temporarily unavailable for {0} seconds")]
    Unavailable(u64),
    #[error("Cancelled")]
    Cancelled,
    #[error("Stream requires a media downloader")]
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

#[derive(Clone)]
pub struct File {
    info: Info,
    id: String,
    host: &'static str,
    url: Url,
    referer: Url,
    cookies: CookieJar,
    cancel: CancelToken,
}

fn allowed(site: &str, h: &str) -> bool {
    on_domain(h, site)
        || match site {
            "imgbb.com" => on_domain(h, "ibb.co"),
            "danbooru.donmai.us" => on_domain(h, "donmai.us"),
            "tbib.org" | "safebooru.org" => on_domain(h, "booru.org"),
            "bandcamp.com" => on_domain(h, "bcbits.com"),
            "audiomack.com" => on_domain(h, "audiomack.world") || on_domain(h, "audiomack.net"),
            "newgrounds.com" => on_domain(h, "ngfiles.com"),
            _ => false,
        }
}

fn scope() -> Scope {
    Scope {
        label: "Image and audio",
        loopback_var: LOOPBACK_VAR,
        media: |h| ALL_DOMAINS.iter().any(|d| allowed(d, h)),
        plain_media: false,
    }
}

fn media(site: &str, url: &Url) -> Result<(), Error> {
    if url.scheme() != "https"
        || !links::clean(url)
        || !url.host_str().is_some_and(|h| allowed(site, h))
    {
        return Err(Error::Invalid);
    }
    if manifest(url.path()) {
        return Err(Error::Unsupported);
    }
    if site == "imagevenue.com" && url.path().eq_ignore_ascii_case("/no_image.jpg") {
        return Err(Error::Missing);
    }
    Ok(())
}

fn manifest(raw: &str) -> bool {
    rx!(r"\.(?:m3u8|mpd)(?:[?#]|$)").is_match(raw)
}

fn status(code: u16) -> Result<(), Error> {
    match code {
        200..=299 => Ok(()),
        404 | 410 => Err(Error::Missing),
        401 | 403 => Err(Error::Private),
        451 => Err(Error::GeoBlocked),
        429 => Err(Error::Unavailable(300)),
        503 => Err(Error::Unavailable(180)),
        _ => Err(Error::Request),
    }
}

fn validate(page: &Page) -> Result<(), Error> {
    let body = &page.body;
    if page.status == 500
        && page
            .url
            .host_str()
            .is_some_and(|h| on_domain(h, "imagevenue.com"))
    {
        return Err(Error::Missing);
    }
    if rx!(r"cf-chl-|cf-turnstile|challenge-platform").is_match(body) {
        return Err(Error::Captcha);
    }
    if rx!(r"(?:not available|unavailable|blocked) in your (?:country|region)|geo[-_ ]?blocked")
        .is_match(body)
    {
        return Err(Error::GeoBlocked);
    }
    status(page.status)?;
    if rx!(concat!(
        r"adult-only-error|you need a gold account|this (?:track|image|file|song|post) is private",
        r"|login required|account required|sign in to (?:view|listen)"
    ))
    .is_match(body)
    {
        return Err(Error::Private);
    }
    if rx!(concat!(
        r"this image does not exist on this server|<title>404 Not Found",
        r"|the requested URL /img\.php was not found|tempval\.focus\(\)",
        r"|diese seite existiert nicht|the artist requested removal",
        r"|this song cannot be found or has been removed|>\s*this entry was",
        r"|sorry\s*,\s*that something isn['’]t here"
    ))
    .is_match(body)
    {
        return Err(Error::Missing);
    }
    Ok(())
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    check_with(&Net::new(scope())?, url, cancel)
}

fn check_with(api: &dyn Api, url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    let mut file = File::resolve_with(api, url, cancel)?;
    let mut headers = HeaderMap::new();
    headers.insert(header::RANGE, HeaderValue::from_static("bytes=0-0"));
    let response = file.download(api, &headers)?;
    let length = match response.status().as_u16() {
        206 => match response
            .headers()
            .get(header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok()?.parse().ok())
        {
            Some(crate::contentrange::ContentRange::Satisfied(segment)) => segment.total(),
            _ => None,
        },
        200 => response
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()?.parse().ok()),
        _ => return Err(Error::Invalid),
    };
    file.info.size = length.or(file.info.size);
    Ok(file.info)
}

impl File {
    pub fn open(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::resolve(url, cancel)
    }
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::resolve_with(&Net::new(scope())?, url, cancel)
    }

    fn resolve_with(api: &dyn Api, url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        let link = links::parse(url).ok_or(Error::Invalid)?;
        let mut session = Session::new(api, Some(cancel), extract::pages(link.host));
        session.check()?;
        let source = extract::resolve(&link, &mut session)?;
        media(link.host, &source.url)?;
        let referer = if link.host == "vocaroo.com" {
            Url::parse("https://vocaroo.com/").map_err(|_| Error::Invalid)?
        } else {
            link.url.clone()
        };
        Ok(Self {
            info: Info {
                name: safe_component(&source.name).ok_or(Error::Invalid)?,
                size: source.size,
                available: true,
            },
            id: source.id.unwrap_or_else(|| link.id()),
            host: link.host,
            url: source.url,
            referer,
            cookies: session.cookies(),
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
        matches!(
            self.host,
            "imgbb.com"
                | "imagevenue.com"
                | "artstation.com"
                | "yande.re"
                | "clyp.it"
                | "bandcamp.com"
                | "audiomack.com"
                | "newgrounds.com"
        )
    }
    #[must_use]
    pub fn max_chunks(&self, requested: usize) -> usize {
        if matches!(self.host, "yande.re" | "clyp.it") {
            requested.clamp(1, MAX_CHUNKS)
        } else {
            1
        }
    }

    pub fn get(&self, client: &Client, headers: &HeaderMap) -> io::Result<Response> {
        self.fetch(&Net::with_client(client.clone(), scope()), headers)
    }

    pub(crate) fn fetch(&self, api: &dyn Api, headers: &HeaderMap) -> io::Result<Response> {
        self.download(api, headers).map_err(io::Error::other)
    }

    fn download(&self, api: &dyn Api, headers: &HeaderMap) -> Result<Response, Error> {
        let mut url = self.url.clone();
        let mut jar = self.cookies.clone();
        let mut headers = headers.clone();
        if self.host == "artstation.com" {
            headers.insert(
                header::ACCEPT_ENCODING,
                HeaderValue::from_static("identity"),
            );
        }
        let mut referer = self.referer.clone();
        referer.set_query(None);
        headers.insert(
            header::REFERER,
            HeaderValue::from_str(referer.as_str()).map_err(|_| Error::Invalid)?,
        );
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            media(self.host, &url)?;
            let response = api
                .get(&url, &headers, jar.header_for(&url))
                .map_err(|_| Error::Request)?;
            jar.absorb(&url, response.headers());
            if let Some(wait) = crate::retry::response_delay(&response) {
                return Err(Error::Unavailable(wait));
            }
            if let Some(next) = hostweb::redirect(response.status(), response.headers(), &url) {
                url = next?;
                continue;
            }
            if response.status().as_u16() == 416 {
                return Ok(response);
            }
            status(response.status().as_u16())?;
            let mime = response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if mime.contains("mpegurl") || mime.contains("dash+xml") {
                return Err(Error::Unsupported);
            }
            if mime.contains("html")
                || mime.contains("json")
                || mime.starts_with("text/")
                || mime.contains("xml")
            {
                return Err(Error::Invalid);
            }
            if self.host == "imagevenue.com"
                && response
                    .headers()
                    .get(header::ETAG)
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|v| {
                        matches!(
                            v.trim_matches('"'),
                            "182f722b7-171e-479ab58eae440" | "19fdf2cd6-383c-5a4cd5b6710ed"
                        )
                    })
            {
                return Err(Error::Missing);
            }
            return inspect(response);
        }
        Err(Error::Invalid)
    }
}

fn inspect(response: Response) -> Result<Response, Error> {
    use std::io::{BufRead, BufReader};
    if response.status().as_u16() == 206
        && !response
            .headers()
            .get(header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("bytes 0-"))
    {
        return Ok(response);
    }
    let (parts, body) = response.into_parts();
    let mut reader = BufReader::new(body);
    let prefix = reader.fill_buf().map_err(|_| Error::Request)?;
    let text = String::from_utf8_lossy(&prefix[..prefix.len().min(512)]);
    let text = text.trim_start_matches('\u{feff}').trim_start();
    if prefix.is_empty()
        || rx!(r"^<(?:!doctype\s+html|html|head|body|script|title)\b").is_match(text)
    {
        return Err(Error::Invalid);
    }
    if rx!(r"^(?:#EXTM3U|(?:<\?xml[^>]*>\s*)?<MPD\b)").is_match(text) {
        return Err(Error::Unsupported);
    }
    Ok(http::Response::from_parts(parts, Box::new(reader)))
}
