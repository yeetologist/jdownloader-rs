use super::{Visit, header_value, hostweb, links, pages, status, validate};
pub(super) const SCOPE: hostweb::Scope = hostweb::Scope {
    label: "Wave 9 C",
    loopback_var: super::LOOPBACK_VAR,
    plain_media: false,
    media: links::known,
};
impl Visit<'_> {
    pub(super) fn page(&mut self, url: Url) -> Result<String, Error> {
        self.request(url, HeaderMap::new(), None)
    }
    pub(super) fn request(
        &mut self,
        mut url: Url,
        mut h: HeaderMap,
        mut body: Option<String>,
    ) -> Result<String, Error> {
        if self.link.url.origin() == url.origin() && self.link.url != url {
            h.insert(header::REFERER, header_value(self.link.url.as_str())?);
        }
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            validate(self.link.site, &url)?;
            let cookie = self.cookies.header_for(&url);
            let posted = body.is_some();
            let r = match body.take() {
                Some(data) => self.api.post(&url, &h, data, cookie),
                None => self.api.get(&url, &h, cookie),
            }
            .map_err(|_| Error::Network)?;
            self.cookies.absorb(&url, r.headers());
            if (r.status().as_u16() == 400 && links::peer(self.link.site).is_some())
                || (r.status().as_u16() == 500 && self.link.site == "livedrive.com")
            {
                return Err(Error::NotFound);
            }
            status(&r)?;
            if let Some(next) = hostweb::redirect(r.status(), r.headers(), &url) {
                let next = next?;
                if posted {
                    return Err(Error::Restricted);
                }
                if next.origin() != url.origin() {
                    h.clear();
                }
                url = next;
                continue;
            }
            self.link.url = url;
            if self.link.site == "meocloud.pt"
                && r.headers()
                    .get(header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|s| !s.starts_with("text/") && !s.contains("json"))
            {
                self.info.size = r
                    .headers()
                    .get(header::CONTENT_LENGTH)
                    .and_then(|v| v.to_str().ok()?.parse().ok());
                self.info.name = pages::leaf(&self.link.url)?;
                return Ok(String::new());
            }
            let text = hostweb::read_text(r)?;
            if !text.trim_start().starts_with(['{', '[']) {
                pages::errors(&text)?;
            }
            return Ok(text);
        }
        Err(Error::Protocol)
    }
}
use super::{
    Api, Duration, Error, HeaderMap, HeaderValue, LOOPBACK_VAR, Net, Response, Url, header, io,
};

pub(super) struct Pages(pub Net);

impl Api for Pages {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        if !headers.contains_key("x-version") {
            return self.0.get(url, headers, cookie);
        }
        validate("iwara.tv", url).map_err(io::Error::other)?;
        if !url
            .host_str()
            .is_some_and(|h| super::on_domain(h, "iwara.tv"))
            || !url.query_pairs().any(|(k, _)| k == "expires")
        {
            return Err(io::Error::other(Error::InvalidUrl));
        }
        let mut target = url.clone();
        if let Some(port) = std::env::var(LOOPBACK_VAR)
            .ok()
            .and_then(|n| n.parse::<u16>().ok())
            .filter(|p| *p != 0)
        {
            target = Url::parse(&format!(
                "http://127.0.0.1:{port}{}",
                &url[url::Position::BeforePath..]
            ))
            .map_err(io::Error::other)?;
        }
        std::thread::scope(|scope| {
            std::thread::Builder::new()
                .spawn_scoped(scope, move || {
                    tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()?
                        .block_on(request(target, headers, cookie))
                })?
                .join()
                .map_err(|_| io::Error::other(Error::Network))?
        })
    }
    fn post(
        &self,
        url: &Url,
        headers: &HeaderMap,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        self.0.post(url, headers, body, cookie)
    }
}
async fn request(
    url: Url,
    headers: &HeaderMap,
    cookie: Option<HeaderValue>,
) -> io::Result<Response> {
    let failed = |_: reqwest::Error| io::Error::other(Error::Network);
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(30))
        .user_agent(hostweb::UA)
        .build()
        .map_err(failed)?;
    let mut req = client
        .get(url)
        .headers(headers.clone())
        .header(header::ACCEPT_ENCODING, "identity");
    if let Some(c) = cookie {
        req = req.header(header::COOKIE, c);
    }
    let mut r = req.send().await.map_err(failed)?;
    let mut body = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(failed)? {
        if body.len() + chunk.len() > 4 << 20 {
            return Err(io::Error::other(Error::Protocol));
        }
        body.extend_from_slice(&chunk);
    }
    let mut response = Response::new(Box::new(io::Cursor::new(body)));
    *response.status_mut() = r.status();
    *response.headers_mut() = r.headers().clone();
    Ok(response)
}
