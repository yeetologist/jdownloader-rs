use super::{
    ALL_DOMAINS, Api, Duration, Error, HeaderMap, HeaderValue, LOOPBACK_VAR, Net, Response, Url,
    Visit, allowed, header, header_value, hostweb, io, pages, status, validate,
};
pub(super) const SCOPE: hostweb::Scope = hostweb::Scope {
    label: "Wave 9 E",
    loopback_var: super::LOOPBACK_VAR,
    plain_media: false,
    media: |h| ALL_DOMAINS.iter().any(|s| allowed(s, h)),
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
            let r = match body.take() {
                Some(data) => self.api.post(&url, &h, data, cookie),
                None => self.api.get(&url, &h, cookie),
            }
            .map_err(|_| Error::Network)?;
            self.cookies.absorb(&url, r.headers());
            status(&r, self.link.site)?;
            if let Some(next) = hostweb::redirect(r.status(), r.headers(), &url) {
                if h.contains_key(header::AUTHORIZATION)
                    || h.contains_key("x-team")
                    || h.contains_key("instance")
                    || h.contains_key("x-requested-with")
                {
                    return Err(Error::InvalidUrl);
                }
                let next = next?;
                if next.origin() != url.origin() {
                    h.clear();
                }
                url = next;
                continue;
            }
            self.referer = url;
            let text = hostweb::read_text(r)?;
            if !text.trim_start().starts_with(['{', '[']) {
                pages::errors(&text)?;
            }
            return Ok(text);
        }
        Err(Error::Protocol)
    }
}
pub(super) struct Pages(pub Net);

impl Api for Pages {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        if headers.contains_key("instance") {
            if url.host_str() != Some("site-api.project1service.com")
                || !super::rx!(r"^/v2/releases/[0-9]+$").is_match(url.path())
            {
                return Err(io::Error::other(Error::InvalidUrl));
            }
            return authorized("pornportal.com", url, headers, cookie, None);
        }
        if !headers.contains_key(header::AUTHORIZATION) {
            return self.0.get(url, headers, cookie);
        }
        if url.host_str() != Some("api.redgifs.com")
            || !super::rx!(r"^/v2/gifs/[a-z0-9]+$").is_match(url.path())
        {
            return Err(io::Error::other(Error::InvalidUrl));
        }
        authorized("redgifs.com", url, headers, cookie, None)
    }
    fn post(
        &self,
        url: &Url,
        headers: &HeaderMap,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        if headers.contains_key("x-csrftoken") {
            if url.path() != "/api/videos/stream" {
                return Err(io::Error::other(Error::InvalidUrl));
            }
            return authorized("spankbang.com", url, headers, cookie, Some(body));
        }
        if !headers.contains_key("x-team") {
            return self.0.post(url, headers, body, cookie);
        }
        if url.host_str() != Some("app.pluralsight.com") || url.path() != "/video/clips/v3/viewclip"
        {
            return Err(io::Error::other(Error::InvalidUrl));
        }
        authorized("pluralsight.com", url, headers, cookie, Some(body))
    }
}
fn authorized(
    site: &str,
    url: &Url,
    headers: &HeaderMap,
    cookie: Option<HeaderValue>,
    body: Option<String>,
) -> io::Result<Response> {
    validate(site, url).map_err(io::Error::other)?;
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
                    .block_on(request(target, headers, cookie, body))
            })?
            .join()
            .map_err(|_| io::Error::other(Error::Network))?
    })
}
async fn request(
    url: Url,
    headers: &HeaderMap,
    cookie: Option<HeaderValue>,
    body: Option<String>,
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
    let mut req = match body {
        Some(b) => client.post(url).body(b),
        None => client.get(url),
    }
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
