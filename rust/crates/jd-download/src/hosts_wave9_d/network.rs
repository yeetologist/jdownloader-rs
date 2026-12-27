use super::{
    ALL_DOMAINS, Error, HeaderMap, Url, Visit, allowed, header, header_value, hostweb, pages,
    status, validate,
};
pub(super) const SCOPE: hostweb::Scope = hostweb::Scope {
    label: "Wave 9 D",
    loopback_var: super::LOOPBACK_VAR,
    plain_media: false,
    media: |h| {
        ALL_DOMAINS.iter().any(|s| super::on_domain(h, s))
            || [
                "motherless.xxx",
                "myzuka.club",
                "naughtyamerica.com",
                "123pan.com",
                "pcloud.com",
                "wankz.com",
            ]
            .iter()
            .any(|s| allowed(s, h))
    },
};
impl Visit<'_> {
    pub(super) fn page(&mut self, mut url: Url) -> Result<String, Error> {
        let mut h = HeaderMap::new();
        if url.path().starts_with("/Song/GetPlayFileUrl/") {
            h.insert("x-requested-with", header_value("XMLHttpRequest")?);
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
            if url.path().starts_with("/Song/GetPlayFileUrl/") && r.status().as_u16() == 403 {
                return Err(super::wait(10800));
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
            if !matches!(self.link.site, "pastebin.com" | "paste2.org")
                && !text.trim_start().starts_with(['{', '['])
            {
                pages::errors(&text)?;
            }
            return Ok(text);
        }
        Err(Error::Protocol)
    }
}
