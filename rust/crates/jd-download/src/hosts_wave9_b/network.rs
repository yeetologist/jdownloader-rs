use super::{
    ALL_DOMAINS, Error, HeaderMap, Url, Visit, allowed, header, header_value, hostweb, pages,
    status, validate,
};
pub(super) const SCOPE: hostweb::Scope = hostweb::Scope {
    label: "Wave 9 B",
    loopback_var: super::LOOPBACK_VAR,
    plain_media: false,
    media: |h| ALL_DOMAINS.iter().any(|s| allowed(s, h)),
};
impl Visit<'_> {
    pub(super) fn page(&mut self, mut url: Url) -> Result<String, Error> {
        let mut h = HeaderMap::new();
        if self.link.site == "gopro.com" {
            h.insert(
                header::ACCEPT,
                header_value("application/vnd.gopro.jk.media+json; version=2.0.0")?,
            );
        }
        if (self.link.url.origin() == url.origin() && self.link.url != url)
            || (self.link.site == "cyberdrop.cr"
                && url.host_str() == Some("api.cyberdrop.cr")
                && url.path().starts_with("/api/file/info/"))
        {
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
            if self.link.site == "cyberdrop.cr" && r.status().as_u16() == 403 {
                return Err(super::wait(60));
            }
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
impl Visit<'_> {
    pub(super) fn form(&mut self, u: &Url, body: String) -> Result<String, Error> {
        validate(self.link.site, u)?;
        let mut headers = HeaderMap::new();
        if self.link.site == "hentaidude.com" {
            headers.insert(header::ORIGIN, header_value("https://hentaidude.com")?);
        }
        headers.insert("x-requested-with", header_value("XMLHttpRequest")?);
        if self.cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let r = self
            .api
            .post(u, &headers, body, self.cookies.header_for(u))
            .map_err(|_| Error::Network)?;
        self.cookies.absorb(u, r.headers());
        status(&r, self.link.site)?;
        Ok(hostweb::read_text(r)?)
    }
}
