use super::{
    ALL_DOMAINS, Api, CookieJar, Error, File, HeaderMap, HeaderValue, LOOPBACK_VAR, Page, Response,
    Scope, Url, Value, header, hostweb, io, on_domain, rx,
};

pub(super) fn pages(host: &str) -> fn(&str) -> bool {
    match host {
        "onedrive.live.com" => |h| {
            matches!(
                h,
                "api.onedrive.com"
                    | "onedrive.live.com"
                    | "skydrive.live.com"
                    | "1drv.ms"
                    | "sdrv.ms"
                    | "www.1drv.ms"
                    | "www.sdrv.ms"
            )
        },
        "cloud.mail.ru" => |h| h == "cloud.mail.ru",
        "moddb.com" => |h| matches!(h, "moddb.com" | "www.moddb.com"),
        "apkmirror.com" => |h| matches!(h, "apkmirror.com" | "www.apkmirror.com"),
        "uploadhaven.com" => |h| matches!(h, "uploadhaven.com" | "www.uploadhaven.com"),
        "civitai.com" => |h| matches!(h, "civitai.com" | "www.civitai.com"),
        "pinterest.com" => |h| on_domain(h, "pinterest.com"),
        "nexusmods.com" => |h| on_domain(h, "nexusmods.com"),
        "kemono.cr" => |h| h == "kemono.cr",
        "coomer.st" => |h| h == "coomer.st",
        "pawchive.pw" => |h| h == "pawchive.pw",
        _ => |_| false,
    }
}

fn allowed(host: &str, h: &str) -> bool {
    let extra: &[&str] = match host {
        "cloud.mail.ru" => &["datacloudmail.ru"],
        "onedrive.live.com" => &[
            "files.1drv.com",
            "files.live.com",
            "storage.live.com",
            "files.1drvusercontent.com",
        ],
        "civitai.com" => &["civitai.red"],
        "apkmirror.com" => &["apkmirror.net"],
        "moddb.com" => &["fdcservers.net", "modcdn.io"],
        "pinterest.com" => return on_domain(h, "pinimg.com"),
        "tumblr.com" => return h == "vtt.tumblr.com" || on_domain(h, "media.tumblr.com"),
        _ => &[],
    };
    on_domain(h, host) || extra.iter().any(|d| on_domain(h, d))
}

pub(super) fn scope() -> Scope {
    Scope {
        label: "Archive and gallery",
        loopback_var: LOOPBACK_VAR,
        media: |h| ALL_DOMAINS.iter().any(|d| allowed(d, h) || pages(d)(h)),
        plain_media: false,
    }
}
pub(super) fn join(url: &Url, s: &str) -> Result<Url, Error> {
    url.join(s).map_err(|_| Error::Invalid)
}
pub(super) fn json(page: &Page) -> Result<Value, Error> {
    serde_json::from_str(&page.body).map_err(|_| Error::Invalid)
}

fn status(code: u16, body: &str) -> Result<(), Error> {
    let challenge =
        rx!(r"cf-chl-|cf-turnstile|h-captcha|g-recaptcha|challenge-platform|frc-captcha");
    let login = rx!(
        r"you must log in to view|please login or signup|adult-only content|you need to be a member"
    );
    match code {
        404 | 410 => Err(Error::Missing),
        _ if challenge.is_match(body) => Err(Error::Captcha),
        _ if login.is_match(body) => Err(Error::AccountRequired),
        401 => Err(Error::AccountRequired),
        403 => Err(Error::Private),
        429 | 500..=599 => Err(Error::Unavailable(300)),
        200..=299 => Ok(()),
        _ => Err(Error::Request),
    }
}
pub(super) fn checked(page: Page) -> Result<Page, Error> {
    status(page.status, &page.body)?;
    if page.url.path().starts_with("/login") {
        return Err(Error::AccountRequired);
    }
    Ok(page)
}

impl File {
    pub(super) fn validate(&self, url: &Url) -> Result<(), Error> {
        if url.scheme() != "https"
            || url.port().is_some()
            || url.password().is_some()
            || !url.username().is_empty()
            || !url.host_str().is_some_and(|h| allowed(self.host, h))
        {
            return Err(Error::Invalid);
        }
        if rx!(r"\.m3u8$").is_match(url.path()) {
            return Err(Error::Unsupported);
        }
        Ok(())
    }
    pub(super) fn probe(&mut self, api: &dyn Api) -> Result<(), Error> {
        let (response, url, jar) = self.request(api, &self.media, &HeaderMap::new())?;
        status(response.status().as_u16(), "")?;
        let h = response.headers();
        let size = h
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()?.parse().ok());
        let name = jd_form::disposition::filename(
            h.get(header::CONTENT_DISPOSITION)
                .and_then(|v| v.to_str().ok()),
        );
        self.metadata(name.as_deref(), size);
        self.media = url;
        self.cookies = jar;
        Ok(())
    }
    pub(crate) fn fetch(&self, api: &dyn Api, headers: &HeaderMap) -> io::Result<Response> {
        let result = self.request(api, &self.media, headers);
        match (result, &self.fallback) {
            (Err(Error::Invalid | Error::Missing | Error::Private), Some(next)) => {
                self.request(api, next, headers)
            }
            (other, _) => other,
        }
        .map(|(r, _, _)| r)
        .map_err(io::Error::other)
    }
    fn request(
        &self,
        api: &dyn Api,
        start: &Url,
        headers: &HeaderMap,
    ) -> Result<(Response, Url, CookieJar), Error> {
        let mut url = start.clone();
        let mut jar = self.cookies.clone();
        let mut headers = headers.clone();
        for key in [
            header::COOKIE,
            header::AUTHORIZATION,
            header::PROXY_AUTHORIZATION,
            header::REFERER,
            header::HOST,
        ] {
            headers.remove(key);
        }
        if self.host == "tumblr.com" {
            headers.insert(
                header::ACCEPT,
                HeaderValue::from_static(
                    "image/avif,image/webp,image/apng,image/svg+xml,image/*,*/*;q=0.8",
                ),
            );
            headers.insert(
                header::REFERER,
                HeaderValue::from_str(self.source.as_str()).map_err(|_| Error::Invalid)?,
            );
        } else {
            let origin = format!("{}/", self.source.origin().ascii_serialization());
            headers.insert(
                header::REFERER,
                HeaderValue::from_str(&origin).map_err(|_| Error::Invalid)?,
            );
        }
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            self.validate(&url)?;
            if rx!(r"^/(?:account/)?(?:login|signin)(?:\.php|/|$)").is_match(url.path()) {
                return Err(Error::AccountRequired);
            }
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
                return Ok((response, url, jar));
            }
            let response = self.binary(response)?;
            return Ok((response, url, jar));
        }
        Err(Error::Invalid)
    }
    fn binary(&self, response: Response) -> Result<Response, Error> {
        let code = response.status().as_u16();
        let mime = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let archive_text = self.host == "archive.org"
            && (mime.starts_with("text/plain")
                || mime.contains("json") && rx!(r"\.json$").is_match(self.source.path())
                || mime.contains("html")
                    && rx!(r"\.html$").is_match(self.source.path())
                    && response.headers().contains_key(header::CONTENT_DISPOSITION));
        if !archive_text
            && (mime.contains("html") || mime.contains("json") || mime.starts_with("text/"))
        {
            let body = hostweb::read_text(response)?;
            status(code, &body)?;
            if body.contains("Item not available") {
                return Err(Error::Unavailable(300));
            }
            return Err(Error::Invalid);
        }
        status(code, "")?;
        if !matches!(code, 200 | 206)
            || mime.contains("mpegurl")
            || response.headers().contains_key("x-obfuscate")
        {
            return Err(Error::Invalid);
        }
        Ok(response)
    }
}
