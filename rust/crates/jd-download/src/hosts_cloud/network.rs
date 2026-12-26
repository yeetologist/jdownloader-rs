use super::{
    Api, CookieJar, Error, File, HeaderMap, HeaderValue, Net, Response, Site, Url, first, header,
    hostweb, io, links, rx, scope, status, url_name,
};
use std::{
    io::{Cursor, Read},
    time::Duration,
};

pub(super) struct Pages {
    net: Net,
    site: Site,
}
impl Pages {
    pub(super) fn new(site: Site) -> Result<Self, Error> {
        Ok(Self {
            net: Net::new(scope(site))?,
            site,
        })
    }
    fn special(
        &self,
        url: &Url,
        headers: &HeaderMap,
        body: Option<String>,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        if !links::valid(url)
            || url.scheme() != "https"
            || !url.host_str().is_some_and(self.site.allowed())
        {
            return Err(io::Error::other(Error::Refused));
        }
        let mut target = url.clone();
        if let Some(port) = std::env::var(scope(self.site).loopback_var)
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|p| *p != 0)
        {
            target = Url::parse(&format!(
                "http://127.0.0.1:{port}{}",
                &url[url::Position::BeforePath..]
            ))
            .map_err(|_| io::Error::other(Error::Invalid))?;
        }
        std::thread::scope(|s| {
            std::thread::Builder::new()
                .spawn_scoped(s, move || {
                    tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()?
                        .block_on(request(target, headers, body, cookie))
                })?
                .join()
                .map_err(|_| io::Error::other(Error::Request))?
        })
    }
}
async fn request(
    url: Url,
    headers: &HeaderMap,
    body: Option<String>,
    cookie: Option<HeaderValue>,
) -> io::Result<Response> {
    let failed = |_: reqwest::Error| io::Error::other(Error::Request);
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(30))
        .user_agent(hostweb::UA)
        .build()
        .map_err(failed)?;
    let mut req = match body {
        Some(data) => client.post(url).body(data),
        None => client.get(url),
    }
    .headers(headers.clone())
    .header(header::ACCEPT_ENCODING, "identity");
    if let Some(value) = cookie {
        req = req.header(header::COOKIE, value);
    }
    let mut response = req.send().await.map_err(failed)?;
    let mut result = Response::new(Box::new(io::empty()));
    *result.status_mut() = response.status();
    *result.headers_mut() = response.headers().clone();
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(failed)? {
        if data.len() + chunk.len() > 4 << 20 {
            return Err(io::Error::other(Error::Invalid));
        }
        data.extend_from_slice(&chunk);
    }
    *result.body_mut() = Box::new(Cursor::new(data));
    Ok(result)
}
impl Api for Pages {
    fn get(&self, url: &Url, h: &HeaderMap, c: Option<HeaderValue>) -> io::Result<Response> {
        if h.contains_key(header::AUTHORIZATION) || h.contains_key(header::ACCEPT_LANGUAGE) {
            self.special(url, h, None, c)
        } else {
            self.net.get(url, h, c)
        }
    }
    fn post(
        &self,
        url: &Url,
        h: &HeaderMap,
        b: String,
        c: Option<HeaderValue>,
    ) -> io::Result<Response> {
        if h.contains_key("request-token") || h.contains_key("x-csrf-token") {
            self.special(url, h, Some(b), c)
        } else {
            self.net.post(url, h, b, c)
        }
    }
}

fn value(resp: &Response, key: http::HeaderName) -> Option<&str> {
    resp.headers().get(key)?.to_str().ok()
}
pub(super) fn downloadable(resp: &Response) -> bool {
    let mime = value(resp, header::CONTENT_TYPE)
        .unwrap_or_default()
        .to_ascii_lowercase();
    resp.status().is_success()
        && !mime.contains("html")
        && !mime.contains("json")
        && !mime.contains("mpegurl")
        && (resp.headers().contains_key(header::CONTENT_DISPOSITION)
            || !mime.is_empty() && !mime.starts_with("text/"))
}
impl File {
    pub(super) fn connect(
        &self,
        api: &(impl Api + ?Sized),
        headers: &HeaderMap,
        jar: &mut CookieJar,
    ) -> Result<(Url, Response), Error> {
        let mut url = self.direct.clone();
        let mut request = HeaderMap::new();
        for key in [header::RANGE, header::IF_RANGE] {
            if self.resume
                && let Some(v) = headers.get(&key)
            {
                request.insert(key, v.clone());
            }
        }
        if self.site == Site::Stream {
            request
                .entry(header::RANGE)
                .or_insert(HeaderValue::from_static("bytes=0-"));
        }
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            if !links::valid(&url)
                || url.scheme() != "https"
                || !url.host_str().is_some_and(self.site.allowed())
            {
                return Err(Error::Refused);
            }
            if let Some(page) = &self.referer
                && page.host_str() == url.host_str()
            {
                request.insert(
                    header::REFERER,
                    HeaderValue::from_str(page.as_str()).map_err(|_| Error::Invalid)?,
                );
            } else {
                request.remove(header::REFERER);
            }
            let resp = api
                .get(&url, &request, jar.header_for(&url))
                .map_err(|_| Error::Request)?;
            jar.absorb(url.host_str().ok_or(Error::Invalid)?, resp.headers());
            if let Some(delay) = crate::retry::response_delay(&resp) {
                return Err(Error::RateLimited(delay));
            }
            if let Some(next) = hostweb::redirect(resp.status(), resp.headers(), &url) {
                url = next?;
            } else {
                return Ok((url, resp));
            }
        }
        Err(Error::Invalid)
    }
    pub(super) fn probe(&mut self, api: &dyn Api) -> Result<(), Error> {
        let mut jar = self.cookies.clone();
        let (_, resp) = self.connect(api, &HeaderMap::new(), &mut jar)?;
        self.cookies = jar;
        let resp = self.validate(resp)?;
        self.read_metadata(&resp);
        Ok(())
    }
    pub(super) fn read_metadata(&mut self, resp: &Response) {
        self.info.size = value(resp, header::CONTENT_LENGTH)
            .and_then(|v| v.parse().ok())
            .or(self.info.size);
        let Some(cd) = value(resp, header::CONTENT_DISPOSITION) else {
            return;
        };
        if let Some(name) = first(rx!(r#"filename\*=utf-8''([^;]+)"#), cd)
            .or_else(|| first(rx!(r#"filename\s*=\s*"?([^";]+)"#), cd))
            .and_then(url_name)
        {
            self.info.name = Some(name);
        }
    }
    fn validate(&self, mut resp: Response) -> Result<Response, Error> {
        let code = resp.status().as_u16();
        if self.site == Site::Stream && value(&resp, header::CONTENT_LENGTH) == Some("7975279") {
            return Err(Error::Invalid);
        }
        if self.site == Site::Pix
            && code == 200
            && value(&resp, header::CONTENT_TYPE) == Some("text/plain")
        {
            let mut sig = [0; 8];
            resp.body_mut()
                .read_exact(&mut sig)
                .map_err(|_| Error::Invalid)?;
            if !sig.starts_with(&[255, 216, 255])
                && !sig.starts_with(b"\x89PNG")
                && !sig.starts_with(b"GIF8")
            {
                return Err(Error::Invalid);
            }
            let body = std::mem::replace(resp.body_mut(), Box::new(io::empty()));
            *resp.body_mut() = Box::new(Cursor::new(sig).chain(body));
            return Ok(resp);
        }
        if downloadable(&resp)
            && (self.site != Site::Box
                || self.preview
                || resp.headers().contains_key(header::CONTENT_DISPOSITION))
        {
            return Ok(resp);
        }
        let body = hostweb::read_text(resp)?;
        match (self.site, code) {
            (Site::Ice | Site::Mix | Site::Stream, 403 | 404) => Err(Error::Unavailable(3600)),
            (Site::Box, _) if body.contains("error_message_bandwidth") => {
                Err(Error::Unavailable(10800))
            }
            (Site::Send, 416) => Err(Error::Unavailable(30)),
            (Site::Transfer, _) => Err(Error::Unavailable(600)),
            (Site::Fichier, _) => super::web::fichier_errors(code, &body).and(Err(Error::Invalid)),
            (Site::Send, _) => super::web::send_errors(&body)
                .and_then(|()| status(code, &body))
                .and(Err(Error::Unavailable(300))),
            (Site::Dropbox, _) => super::web::dropbox_errors(code, &body).and(Err(Error::Invalid)),
            _ => status(code, &body).and(Err(Error::Invalid)),
        }
    }
    pub(crate) fn fetch(
        &self,
        api: &(impl Api + ?Sized),
        headers: &HeaderMap,
    ) -> io::Result<Response> {
        let (url, response) = self
            .connect(api, headers, &mut self.cookies.clone())
            .map_err(io::Error::other)?;
        if self.site == Site::Sync && url.as_str().contains("errorMaxSessions=MAX_IP") {
            return Err(io::Error::other(Error::Unavailable(300)));
        }
        self.validate(response).map_err(io::Error::other)
    }
}
