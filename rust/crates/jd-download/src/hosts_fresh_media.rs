mod extract;
mod links;
mod players;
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

pub const LOOPBACK_VAR: &str = "JD_HOSTS_FRESH_MEDIA_LOOPBACK_PORT";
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
    ALL_DOMAINS
        .iter()
        .any(|d| links::primary(d) == site && on_domain(h, d))
        || match site {
            "servustv.com" | "pm-wissen.com" => ["redbull.com", "redbull.tv", "rbmbtnx.net"]
                .iter()
                .any(|d| on_domain(h, d)),
            "youku.com" => on_domain(h, "ykimg.com"),
            "hentai.animestigma.com" => on_domain(h, "animestigma.com"),
            _ => false,
        }
}

fn scope() -> Scope {
    Scope {
        label: "Fresh media",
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
    if matches!(page.status, 404 | 410) {
        return Err(Error::Missing);
    }
    if rx!(r"cf-chl-|cf-turnstile|challenge-platform|g-recaptcha|h-captcha|grecaptcha\.execute")
        .is_match(body)
    {
        return Err(Error::Captcha);
    }
    if rx!(r"(?:not available|unavailable|blocked) in your (?:country|region)|geo[-_ ]?blocked")
        .is_match(body)
    {
        return Err(Error::GeoBlocked);
    }
    status(page.status)?;
    if rx!(concat!(
        r"only available to members|(?:video|file) is private|login required",
        r"|account required|please log in to watch"
    ))
    .is_match(body)
    {
        return Err(Error::Private);
    }
    if rx!(concat!(
        r#"no such video|<title>(?:404 Not Found|PORN\.COM</title>)|id="error"><h2>404"#,
        r#"|<source\s+src\s*=\s*["']https?:///videos/"#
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
    if site_host(url) == Some("youku.com") && url.path().starts_with("/playlist/m3u8") {
        return Err(Error::Unsupported);
    }
    let (info, file) = lookup(api, url, cancel)?;
    let Some(file) = file else { return Ok(info) };
    if matches!(
        file.host,
        "manyvids.com" | "vixeo.io" | "hentai.animestigma.com"
    ) {
        return Ok(info);
    }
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
    Ok(Info {
        size: length.or(info.size),
        ..info
    })
}

fn lookup(api: &dyn Api, url: &Url, cancel: &CancelToken) -> Result<(Info, Option<File>), Error> {
    let link = links::parse(url).ok_or(Error::Invalid)?;
    let mut web = Session::new(api, Some(cancel), extract::pages(link.host));
    web.check()?;
    let source = extract::resolve(&link, &mut web)?;
    let info = Info {
        name: safe_component(&source.name).ok_or(Error::Invalid)?,
        size: source.size,
        available: true,
    };
    let Some(url) = source.url else {
        return Ok((info, None));
    };
    media(link.host, &url)?;
    let mut referer = link.url.clone();
    referer.set_fragment(None);
    let file = File {
        info: info.clone(),
        id: link.id(),
        host: link.host,
        url,
        referer,
        cookies: web.cookies(),
        cancel: cancel.clone(),
    };
    Ok((info, Some(file)))
}

impl File {
    pub fn open(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::resolve(url, cancel)
    }
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::resolve_with(&Net::new(scope())?, url, cancel)
    }

    fn resolve_with(api: &dyn Api, url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        let (_, file) = lookup(api, url, cancel)?;
        file.ok_or_else(|| match site_host(url) {
            Some("feemoo.com") => Error::Private,
            Some("hqq.tv") => Error::Captcha,
            _ => Error::Unsupported,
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
        self.host != "feemoo.com"
    }
    #[must_use]
    pub fn max_chunks(&self, requested: usize) -> usize {
        if matches!(
            self.host,
            "porn.com" | "hentai.animestigma.com" | "peestream.com" | "feemoo.com"
        ) {
            1
        } else {
            requested.clamp(1, MAX_CHUNKS)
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
        headers.remove(header::AUTHORIZATION);
        headers.remove(header::COOKIE);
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
            if self.host == "youku.com" && mime.contains("json") {
                return youku_error(response);
            }
            if mime.contains("html")
                || mime.contains("json")
                || mime.starts_with("text/")
                || mime.contains("xml")
            {
                return Err(Error::Invalid);
            }
            return inspect(response);
        }
        Err(Error::Invalid)
    }
}

fn youku_error(response: Response) -> Result<Response, Error> {
    let body = hostweb::read_text(response)?;
    let json: serde_json::Value = serde_json::from_str(&body).map_err(|_| Error::Invalid)?;
    Err(match json["data"]["error"]["code"].as_i64() {
        Some(-4001) => Error::GeoBlocked,
        Some(-6001) => Error::Missing,
        Some(-6004) => Error::Unavailable(3600),
        _ => Error::Invalid,
    })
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
