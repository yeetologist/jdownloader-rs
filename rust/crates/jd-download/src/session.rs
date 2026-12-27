use crate::transport::{Client, Timeouts};
use http::{
    HeaderMap, HeaderValue, Response,
    header::{IF_RANGE, LOCATION, RANGE, SET_COOKIE},
};
use jd_form::{
    chain::MAX_REDIRECTS,
    cookiecache::{Cache, Clock},
    destination::validate,
};
use reqwest::Url;
use std::{
    collections::HashSet,
    fmt,
    io::{self, ErrorKind, Read},
    time::SystemTime,
};

const COOKIE_LIMIT: usize = 64;
const COOKIE_BYTES: usize = 4096;
const HEADER_BYTES: usize = 8192;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidUrl,
    MissingRange,
    InvalidLocation,
    OriginChange,
    Cycle,
    Limit,
    CookieHeader,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidUrl => "invalid HTTP URL",
            Self::MissingRange => "conditional range requires a range",
            Self::InvalidLocation => "invalid redirect location",
            Self::OriginChange => "redirect changes origin",
            Self::Cycle => "redirect cycle detected",
            Self::Limit => "too many redirects",
            Self::CookieHeader => "invalid or oversized session cookie header",
        })
    }
}

impl std::error::Error for Error {}

impl From<Error> for io::Error {
    fn from(error: Error) -> Self {
        let kind = match error {
            Error::InvalidUrl | Error::MissingRange => ErrorKind::InvalidInput,
            Error::OriginChange => ErrorKind::PermissionDenied,
            _ => ErrorKind::InvalidData,
        };
        Self::new(kind, error)
    }
}

#[derive(Clone)]
struct WallClock;

impl Clock for WallClock {
    fn now_ms(&self) -> i64 {
        let elapsed = SystemTime::UNIX_EPOCH.elapsed().unwrap_or_default();
        i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
    }
}

#[derive(Clone)]
pub struct Session {
    client: Client,
    origin: Option<String>,
    cookies: Cache<WallClock>,
}

impl Session {
    pub fn new() -> io::Result<Self> {
        Self::with_timeouts(Timeouts::default())
    }

    pub fn with_timeouts(timeouts: Timeouts) -> io::Result<Self> {
        Ok(Self {
            client: Client::with_timeouts(timeouts)?,
            origin: None,
            cookies: Cache::new(WallClock, COOKIE_LIMIT),
        })
    }

    pub fn get_gofile(
        &self,
        file: &crate::gofile::File,
        headers: &HeaderMap,
    ) -> io::Result<crate::probe::Response> {
        file.get(&self.client, headers)
    }

    pub fn get_pixeldrain(
        &self,
        file: &crate::pixeldrain::File,
        headers: &HeaderMap,
    ) -> io::Result<crate::probe::Response> {
        file.get(&self.client, headers)
    }

    pub fn get_filester(
        &self,
        file: &crate::filester::File,
        headers: &HeaderMap,
    ) -> io::Result<crate::probe::Response> {
        file.get(&self.client, headers)
    }

    pub fn get_cyberfile(
        &self,
        file: &crate::cyberfile::File,
        headers: &HeaderMap,
    ) -> io::Result<crate::probe::Response> {
        file.get(&self.client, headers)
    }

    pub fn get_kvs(
        &self,
        file: &crate::kvs::File,
        headers: &HeaderMap,
    ) -> io::Result<crate::probe::Response> {
        file.get(&self.client, headers)
    }

    pub fn get_xfs(
        &self,
        file: &crate::xfs::File,
        headers: &HeaderMap,
    ) -> io::Result<crate::probe::Response> {
        file.get(&self.client, headers)
    }

    pub fn get_templates(
        &self,
        file: &crate::templates::File,
        headers: &HeaderMap,
    ) -> io::Result<crate::probe::Response> {
        file.get(&self.client, headers)
    }

    pub fn get_hosts(
        &self,
        file: &crate::hosts::File,
        headers: &HeaderMap,
    ) -> io::Result<crate::probe::Response> {
        file.get(&self.client, headers)
    }

    pub fn get_googledrive(
        &self,
        file: &crate::googledrive::File,
        headers: &HeaderMap,
    ) -> io::Result<crate::probe::Response> {
        file.get(&self.client, headers)
    }

    pub fn get_mediafire(
        &self,
        file: &crate::mediafire::File,
        headers: &HeaderMap,
    ) -> io::Result<crate::probe::Response> {
        file.get(&self.client, headers)
    }

    pub fn get_k2s(
        &self,
        file: &crate::k2s::File,
        headers: &HeaderMap,
    ) -> io::Result<crate::probe::Response> {
        file.get(&self.client, headers)
    }

    pub fn get_turbobit(
        &self,
        file: &crate::turbobit::File,
        headers: &HeaderMap,
    ) -> io::Result<crate::probe::Response> {
        file.get(&self.client, headers)
    }

    pub fn get_rapidgator(
        &self,
        file: &crate::rapidgator::File,
        headers: &HeaderMap,
    ) -> io::Result<crate::probe::Response> {
        file.get(&self.client, headers)
    }

    pub fn get(
        &mut self,
        url: &str,
        headers: &HeaderMap,
    ) -> io::Result<Response<Box<dyn Read + Send>>> {
        self.get_media(url, headers, None)
    }

    pub fn get_media(
        &mut self,
        url: &str,
        headers: &HeaderMap,
        page: Option<&Url>,
    ) -> io::Result<crate::probe::Response> {
        if headers.contains_key(IF_RANGE) && !headers.contains_key(RANGE) {
            return Err(Error::MissingRange.into());
        }
        let mut current = validate(url).map_err(|_| Error::InvalidUrl)?;
        let origin = current.origin().ascii_serialization();
        if self.origin.as_ref() != Some(&origin) {
            self.cookies = Cache::new(WallClock, COOKIE_LIMIT);
            self.origin = Some(origin);
        }
        let mut visited = HashSet::new();
        for _ in 0..=MAX_REDIRECTS {
            if !visited.insert(current.clone()) {
                return Err(Error::Cycle.into());
            }
            let cookie = self.cookie_header(&current)?;
            let referer = page.and_then(|page| crate::bunkr::referer(page, &current));
            let mut response =
                self.client
                    .get_scoped(current.as_str(), headers, cookie, referer)?;
            self.store(&current, response.headers());
            response.headers_mut().remove(SET_COOKIE);
            if !matches!(response.status().as_u16(), 301..=303 | 307 | 308) {
                return Ok(response);
            }
            current = redirect(&current, response.headers())?;
        }
        Err(Error::Limit.into())
    }

    fn store(&mut self, url: &Url, headers: &HeaderMap) {
        let host = url.host_str().unwrap_or_default();
        for value in headers.get_all(SET_COOKIE) {
            if value.as_bytes().len() <= COOKIE_BYTES
                && let Ok(text) = value.to_str()
                && let Some((key, _)) = text.split(';').next().and_then(|pair| pair.split_once('='))
                && http::HeaderName::from_bytes(key.trim().as_bytes()).is_ok()
            {
                let _ = self
                    .cookies
                    .store(host, url.path(), url.scheme() == "https", text);
            }
        }
    }

    fn cookie_header(&self, url: &Url) -> Result<Option<HeaderValue>, Error> {
        let host = url.host_str().ok_or(Error::InvalidUrl)?;
        let mut text = String::new();
        for cookie in self
            .cookies
            .matching(host, url.path(), url.scheme() == "https")
        {
            if !text.is_empty() {
                text.push_str("; ");
            }
            text.push_str(&cookie.key);
            text.push('=');
            text.push_str(cookie.value.as_deref().unwrap_or_default());
            if text.len() > HEADER_BYTES {
                return Err(Error::CookieHeader);
            }
        }
        if text.is_empty() {
            return Ok(None);
        }
        HeaderValue::from_str(&text)
            .map(Some)
            .map_err(|_| Error::CookieHeader)
    }
}

fn redirect(current: &Url, headers: &HeaderMap) -> Result<Url, Error> {
    let mut locations = headers.get_all(LOCATION).iter();
    let location = locations
        .next()
        .and_then(|v| v.to_str().ok())
        .ok_or(Error::InvalidLocation)?;
    if locations.next().is_some()
        || location.is_empty()
        || location
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return Err(Error::InvalidLocation);
    }
    let target = if location.starts_with("//") {
        validate(&format!("{}:{location}", current.scheme()))
    } else if location
        .split(['/', '?', '#'])
        .next()
        .is_some_and(|s| s.contains(':'))
    {
        validate(location)
    } else {
        let joined = current.join(location).map_err(|_| Error::InvalidLocation)?;
        validate(joined.as_str())
    }
    .map_err(|_| Error::InvalidLocation)?;
    if target.origin() != current.origin() {
        return Err(Error::OriginChange);
    }
    Ok(target)
}
