use super::{
    ALL_DOMAINS, Error, HeaderMap, Url, Visit, allowed, header, header_value, hostweb, pages,
    status, validate,
};
pub(super) const SCOPE: hostweb::Scope = hostweb::Scope {
    label: "Wave 9 A",
    loopback_var: super::LOOPBACK_VAR,
    plain_media: false,
    media: |h| ALL_DOMAINS.iter().any(|s| allowed(s, h)),
};
impl Visit<'_> {
    pub(super) fn page(&mut self, mut url: Url) -> Result<String, Error> {
        let mut h = HeaderMap::new();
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
}
pub(super) fn buzz_redirect(r: super::Response, url: &Url) -> Result<Url, Error> {
    let redirect = r
        .headers()
        .get("hx-redirect")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let body = hostweb::read_text(r)?;
    pages::errors(&body)?;
    let next = redirect
        .as_deref()
        .or_else(|| {
            super::first(
                super::rx!(r#"hx-get\s*=\s*["']([^"']*download[^"']*)"#),
                &body,
            )
        })
        .ok_or(Error::Protocol)?;
    url.join(&super::decode(next))
        .map_err(|_| Error::InvalidUrl)
}
pub(super) fn adrive_next(body: &str, url: &Url) -> Result<Url, Error> {
    if body.contains("File overlimit") {
        return Err(super::wait(600));
    }
    if body.contains("File doesn't exist") || body.contains("/public/noexist") {
        return Err(Error::NotFound);
    }
    let src = super::first(
        super::rx!(r#"["']((?:https?://[^/"']+)?/public/view/[^<>"']+)["']"#),
        body,
    )
    .ok_or(Error::Protocol)?;
    url.join(&super::decode(src)).map_err(|_| Error::InvalidUrl)
}
