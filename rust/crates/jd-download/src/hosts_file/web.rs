use super::{
    Api, Client, Error, File, HeaderMap, HeaderValue, Page, Response, Url, decode, detection,
    first, header, hostweb, io, join, rx,
};
use crate::{
    hostweb::{Net, Scope},
    providers::on_domain,
};

const WORK_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

fn supported(host: &str) -> bool {
    super::ALL_DOMAINS.iter().any(|d| on_domain(host, d))
        || on_domain(host, "paster.vip")
        || on_domain(host, "infomaniak.com")
        || on_domain(host, "infomaniak.ch")
}

const SCOPE: Scope = Scope {
    label: "File host",
    loopback_var: "JD_HOSTS_FILE_LOOPBACK",
    media: supported,
    plain_media: false,
};

pub(super) struct Network {
    client: Client,
    net: Net,
}
impl Network {
    pub fn new() -> Result<Self, Error> {
        Ok(Self::with_client(
            Client::new().map_err(|_| Error::Request)?,
        ))
    }
    pub fn with_client(client: Client) -> Self {
        Self {
            net: Net::with_client(client.clone(), SCOPE),
            client,
        }
    }
}

impl Api for Network {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        let work = url
            .host_str()
            .is_some_and(|h| on_domain(h, "workupload.com"));
        if !work
            && !headers.contains_key(header::ACCEPT)
            && !headers.contains_key("x-page-token")
            && !headers.contains_key("sec-fetch-mode")
        {
            return self.net.get(url, headers, cookie);
        }
        if !safe(url) {
            return Err(io::Error::other(Error::Refused));
        }
        let mut extra = headers.clone();
        let referer = extra.remove(header::REFERER);
        let agent = if work { WORK_UA } else { hostweb::UA };
        let mut target = url.clone();
        if let Some(port) = std::env::var(SCOPE.loopback_var)
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|p| *p != 0)
        {
            target
                .set_host(Some("127.0.0.1"))
                .map_err(io::Error::other)?;
            target
                .set_scheme("http")
                .map_err(|()| io::Error::other(Error::Invalid))?;
            target
                .set_port(Some(port))
                .map_err(|()| io::Error::other(Error::Invalid))?;
        }
        let result = self.client.get_with_headers(
            target.as_str(),
            &extra,
            cookie.clone(),
            referer.as_ref().and_then(|r| r.to_str().ok()),
            Some(agent),
        );
        if headers.contains_key("sec-fetch-mode")
            && result
                .as_ref()
                .is_err_and(|e| e.kind() == io::ErrorKind::InvalidInput)
        {
            for key in [
                "sec-fetch-mode",
                "sec-fetch-user",
                "upgrade-insecure-requests",
            ] {
                extra.remove(key);
            }
            return self.client.get_with_headers(
                target.as_str(),
                &extra,
                cookie,
                referer.as_ref().and_then(|r| r.to_str().ok()),
                Some(agent),
            );
        }
        result
    }
    fn post(
        &self,
        url: &Url,
        headers: &HeaderMap,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        self.net.post(url, headers, body, cookie)
    }
}

fn safe(url: &Url) -> bool {
    url.scheme() == "https"
        && url.host_str().is_some_and(supported)
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}

pub(super) fn restriction(status: u16, body: &str) -> Option<Error> {
    if detection::detect_page_challenge(status, None, body).is_some()
        || body.contains("fa fa-shield-check")
    {
        Some(Error::Captcha)
    } else if rx!(r"(?:premium (?:account |membership )?required|premium users only)")
        .is_match(body)
    {
        Some(Error::Premium)
    } else if status == 401 || rx!(r"(?:login required|please log in to download)").is_match(body) {
        Some(Error::Account)
    } else if status == 403 {
        Some(Error::Refused)
    } else if status >= 500 {
        Some(Error::Unavailable(300))
    } else {
        None
    }
}

pub(super) fn checked(page: Page) -> Result<Page, Error> {
    if matches!(page.status, 404 | 410) {
        return Err(Error::Missing);
    }
    if let Some(err) = restriction(page.status, &page.body) {
        return Err(err);
    }
    if page.status >= 400 || page.downloadable {
        return Err(Error::Invalid);
    }
    Ok(page)
}

fn binary(response: &Response) -> bool {
    let value = |key| {
        response
            .headers()
            .get(key)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_ascii_lowercase()
    };
    let mime = value(header::CONTENT_TYPE);
    response.status().is_success()
        && !mime.contains("html")
        && !mime.contains("json")
        && (value(header::CONTENT_DISPOSITION).contains("attachment")
            || !mime.is_empty() && !mime.starts_with("text/") && !mime.contains("javascript"))
}

impl File {
    pub(super) fn validate(&self, url: &Url) -> Result<(), Error> {
        let h = url.host_str().ok_or(Error::Invalid)?;
        let allowed = on_domain(h, self.host)
            || match self.host {
                "buzzheavier.com" => on_domain(h, "bzzhr.co") || on_domain(h, "bzzhr.to"),
                "vikingfile.com" => {
                    on_domain(h, "vik1ngf1le.online") || on_domain(h, "vikingf1le.us.to")
                }
                "qiwi.gg" => on_domain(h, "spyderrock.com"),
                "ranoz.gg" => on_domain(h, "paster.vip"),
                "swisstransfer.com" => {
                    on_domain(h, "infomaniak.com") || on_domain(h, "infomaniak.ch")
                }
                _ => false,
            };
        if safe(url) && allowed {
            Ok(())
        } else {
            Err(Error::Refused)
        }
    }

    pub(super) fn probe_mirror(&mut self, api: &impl Api) -> Result<(), Error> {
        let response = self
            .stream(api, &HeaderMap::new())
            .map_err(|err| match err {
                Error::Unavailable(_) => Error::Unavailable(60),
                other => other,
            })?;
        if !binary(&response) {
            return Err(Error::Unavailable(60));
        }
        self.referer = Some(self.media.clone());
        Ok(())
    }

    fn referrer(&self, page: &Url, url: &Url) -> Result<HeaderValue, Error> {
        let origin;
        let value = if url.host_str().is_some_and(|h| on_domain(h, self.host)) {
            page.as_str()
        } else {
            origin = join(page, "/")?;
            origin.as_str()
        };
        HeaderValue::from_str(value).map_err(|_| Error::Invalid)
    }

    pub(crate) fn fetch(&self, api: &impl Api, headers: &HeaderMap) -> io::Result<Response> {
        self.stream(api, headers).map_err(io::Error::other)
    }

    fn stream(&self, api: &impl Api, headers: &HeaderMap) -> Result<Response, Error> {
        let mut url = self.media.clone();
        let mut cookies = self.cookies.clone();
        let mut referer = self.referer.as_ref();
        let mut second = None;
        let mut request = HeaderMap::new();
        for (name, value) in headers {
            if !matches!(
                *name,
                header::RANGE | header::IF_RANGE | header::ACCEPT_ENCODING
            ) {
                return Err(Error::Invalid);
            }
            request.insert(name, value.clone());
        }
        request.insert(
            header::ACCEPT_ENCODING,
            HeaderValue::from_static("identity"),
        );
        for _ in 0..=5 {
            self.validate(&url)?;
            let mut h = request.clone();
            if let Some(page) = referer {
                h.insert(header::REFERER, self.referrer(page, &url)?);
            }
            if let Some(token) = &self.token
                && url.origin() == self.media.origin()
            {
                h.insert("x-page-token", token.clone());
            }
            let response = api
                .get(&url, &h, cookies.header_for(&url))
                .map_err(|_| Error::Request)?;
            cookies.absorb(url.host_str().ok_or(Error::Invalid)?, response.headers());
            let status = response.status().as_u16();
            if status == 429 {
                return Err(Error::RateLimited(
                    crate::retry::response_delay(&response).unwrap_or(60),
                ));
            }
            if let Some(delay) = crate::retry::response_delay(&response) {
                return Err(Error::Unavailable(delay));
            }
            if let Some(next) = hostweb::redirect(response.status(), response.headers(), &url) {
                url = next?;
                continue;
            }
            if binary(&response) || status == 416 {
                return Ok(response);
            }
            let hx = response
                .headers()
                .get("hx-redirect")
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);
            let body = hostweb::read_text(response)?;
            if second.is_none() {
                let next = match self.host {
                    "filebin.net" => Some(self.media.clone()),
                    "buzzheavier.com" | "fuckingfast.net" => hx
                        .or_else(|| {
                            first(rx!(r#"hx-get\s*=\s*["']([^"']*download[^"']*)"#), &body)
                                .map(decode)
                        })
                        .map(|p| join(&url, &p))
                        .transpose()?,
                    _ => None,
                };
                if let Some(next) = next {
                    second = Some(url);
                    referer = second.as_ref();
                    url = next;
                    continue;
                }
            }
            return Err(self.failure(status, &body, &url));
        }
        Err(Error::Refused)
    }

    fn failure(&self, status: u16, body: &str, url: &Url) -> Error {
        match self.host {
            "swisstransfer.com"
                if body
                    .to_ascii_lowercase()
                    .contains("download number exceeded") =>
            {
                Error::Missing
            }
            "workupload.com" if url.path().contains("/file/") => Error::Unavailable(600),
            "krakenfiles.com" if status == 405 => Error::Unavailable(3600),
            "vikingfile.com" | "krakenfiles.com" | "filebin.net" if matches!(status, 403 | 404) => {
                Error::Unavailable(3600)
            }
            "qiwi.gg" | "transfer.sh" if matches!(status, 403 | 404) => Error::Unavailable(300),
            _ if matches!(status, 403 | 404 | 408) && self.host != "workupload.com" => {
                Error::Unavailable(3600)
            }
            _ => restriction(status, body).unwrap_or(Error::Unavailable(300)),
        }
    }
}
