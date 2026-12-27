use super::{
    ALL_DOMAINS, Api, Client, Error, HeaderMap, HeaderValue, LOOPBACK_VAR, Response, Url, Visit,
    allowed, first, header, header_value, hostweb, io, pages, rx, status, validate,
};

pub(super) fn dj_stream(u: &Url) -> bool {
    u.host_str() == Some("mp372dj.lianzhixiu.com")
        && u.port() == Some(37373)
        && u.path().starts_with("/m4adj/")
}
pub(super) struct Net {
    normal: hostweb::Net,
    client: Client,
}
impl Net {
    pub(super) fn new() -> Result<Self, Error> {
        Ok(Self::with_client(
            Client::new().map_err(|_| Error::Network)?,
        ))
    }
    pub(super) fn with_client(client: Client) -> Self {
        let normal = hostweb::Net::with_client(
            client.clone(),
            hostweb::Scope {
                label: "Wave 7 B",
                loopback_var: LOOPBACK_VAR,
                plain_media: false,
                media: |h| ALL_DOMAINS.iter().any(|s| allowed(s, h)),
            },
        );
        Self { normal, client }
    }
}
impl Api for Net {
    fn get(&self, u: &Url, h: &HeaderMap, c: Option<HeaderValue>) -> io::Result<Response> {
        if !dj_stream(u) {
            return self.normal.get(u, h, c);
        }
        validate("72dj.com", u).map_err(io::Error::other)?;
        if std::env::var(LOOPBACK_VAR)
            .ok()
            .and_then(|p| p.parse::<u16>().ok())
            .is_some_and(|p| p > 0)
        {
            let mut local = u.clone();
            local
                .set_port(None)
                .map_err(|()| io::Error::other("Invalid port"))?;
            return self.normal.get(&local, h, c);
        }
        self.client
            .get_with_headers(u.as_str(), h, None, None, Some(hostweb::UA))
    }
    fn post(
        &self,
        u: &Url,
        h: &HeaderMap,
        b: String,
        c: Option<HeaderValue>,
    ) -> io::Result<Response> {
        self.normal.post(u, h, b, c)
    }
}
impl Visit<'_> {
    pub(super) fn page(&mut self, mut url: Url) -> Result<String, Error> {
        let mut h = HeaderMap::new();
        if self.link.site == "alphatv.gr" {
            h.insert(
                "x-requested-with",
                HeaderValue::from_static("XMLHttpRequest"),
            );
        }
        if self.link.url.origin() == url.origin() && self.link.url != url {
            h.insert(header::REFERER, header_value(self.link.url.as_str())?);
        }
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            validate(self.link.site, &url)?;
            let r = self
                .api
                .get(&url, &h, self.cookies.header_for(&url))
                .map_err(|_| Error::Network)?;
            self.cookies.absorb(&url, r.headers());
            status(&r, self.link.site)?;
            if let Some(next) = hostweb::redirect(r.status(), r.headers(), &url) {
                let next = next?;
                if next.origin() != url.origin() {
                    h.clear();
                }
                url = next;
                continue;
            }
            self.link.url = url;
            let text = hostweb::read_text(r)?;
            if !text.trim_start().starts_with(['{', '[']) {
                pages::errors(&text)?;
            }
            return Ok(text);
        }
        Err(Error::Protocol)
    }
    pub(super) fn follow(&mut self, path: &str) -> Result<String, Error> {
        let u = self.target(path)?.ok_or(Error::Protocol)?;
        self.page(u)
    }
    pub(super) fn prime_download(&mut self) -> Result<Option<Url>, Error> {
        let u = self
            .link
            .url
            .as_str()
            .replacen("/Media-page-", "/Media-download-", 1);
        let url = Url::parse(&u).map_err(|_| Error::InvalidUrl)?;
        validate(self.link.site, &url)?;
        let mut h = HeaderMap::new();
        h.insert(header::REFERER, header_value(self.link.url.as_str())?);
        let r = self
            .api
            .get(&url, &h, self.cookies.header_for(&url))
            .map_err(|_| Error::Network)?;
        self.cookies.absorb(&url, r.headers());
        status(&r, self.link.site)?;
        self.link.url = url;
        if let Some(next) = hostweb::redirect(r.status(), r.headers(), &self.link.url) {
            return self.target(next?.as_str());
        }
        let text = hostweb::read_text(r)?;
        pages::errors(&text)?;
        let src = first(
            rx!(r#"class=["']download(?:_link)?["']\s+href=["']?([^"'<> ]+)"#),
            &text,
        )
        .or_else(|| first(rx!(r#""(https?://[^/"]+/dl[0-9]+/[^"]+)""#), &text));
        self.target(src.ok_or(Error::Protocol)?)
    }
}
