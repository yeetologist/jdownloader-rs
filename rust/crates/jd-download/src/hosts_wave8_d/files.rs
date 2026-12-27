use super::{
    Error, HeaderMap, HeaderValue, Url, Visit, decode, first, header, header_value, json, rx,
    safe_component, size, wait,
};

pub(super) fn media_error(site: &str, body: &str) -> Error {
    if captcha(body) {
        return Error::CaptchaRequired;
    }
    match site {
        "video.google.com" if body.len() < 100 => wait(3600),
        "vivud.com" | "jizzbunker.com" => wait(600),
        "rghost.net" | "boyztube.com" | "youramateurporn.com" => Error::RateLimited(None),
        _ => Error::Protocol,
    }
}
fn captcha(body: &str) -> bool {
    rx!(r#"g-recaptcha|h-captcha|cf-turnstile|name=["']captcha["']"#).is_match(body)
}
impl Visit<'_> {
    pub(super) fn resolve(&mut self) -> Result<Option<Url>, Error> {
        match self.link.site {
            "vipissy.com" => return Err(Error::AccountRequired),
            "ironfiles.net" => return self.iron(),
            "videopress.com" => return self.press(),
            "video.google.com" => return self.google(),
            "boyztube.com" => self
                .cookies
                .set_domain("boyztube.com", "hasAcceptedWarning", "1"),
            _ => {}
        }
        let url = if self.link.site == "youramateurporn.com"
            && self.link.url.path().starts_with("/embed/")
        {
            self.endpoint(&format!(
                "https://www.youramateurporn.com/video/dummy-{}.html",
                self.link.fid
            ))?
        } else {
            self.link.url.clone()
        };
        let (page, body) = self.page(url)?;
        self.link.url = page;
        if self.download && captcha(&body) {
            return Err(Error::CaptchaRequired);
        }
        match self.link.site {
            "gfile.ro" => self.gfile(&body),
            "rghost.net" => self.ghost(&body),
            "boxca.com" => self.boxca(&body),
            "filesonic.me" | "anonym.ninja" => self.simple(&body),
            "pandora.tv" => self.pandora(&body),
            site if super::links::rtl(site) => self.rtl(&body),
            _ => self.video(&body),
        }
    }
    fn metadata(&mut self, name: Option<&str>, bytes: Option<&str>) {
        if let Some(n) = name {
            n.trim().clone_into(&mut self.info.name);
        }
        self.info.size = bytes.and_then(|v| size(v, None));
    }
    fn simple(&mut self, b: &str) -> Result<Option<Url>, Error> {
        let path = if self.link.site == "filesonic.me" {
            if !b.contains(&self.link.fid) || rx!(r">\s*404 file not found").is_match(b) {
                return Err(Error::NotFound);
            }
            self.metadata(
                first(rx!(r#"/file_icon\.png["']>([^<>]+)<"#), b),
                first(rx!(r"File Size\s*:\s*<strong>\s*\(([^)]+)\)"), b),
            );
            format!("/s1_download.php?id={}", self.link.fid)
        } else {
            self.metadata(
                first(
                    rx!(r#"/images/icons/[a-z0-9]+\.png["']\s+alt=["']([^"']+)"#),
                    b,
                ),
                first(rx!(r"Download File \(([^)]+)\)"), b),
            );
            format!("/download/file/request/{}", self.link.fid)
        };
        self.target(&path)
    }
    fn gfile(&mut self, b: &str) -> Result<Option<Url>, Error> {
        if let Some(m) = first(
            rx!(r"Te rugăm să reîncerci peste <span[^>]*>\s*(\d+)\s*</span>\s*minute"),
            &decode(b),
        ) {
            return Err(wait(
                m.parse::<u64>()
                    .map_err(|_| Error::Protocol)?
                    .saturating_mul(60),
            ));
        }
        if !b.contains(&self.link.fid) || rx!(r#"class=["']errorbox["']"#).is_match(b) {
            return Err(Error::NotFound);
        }
        self.metadata(
            first(rx!(r#"<td align=["']center["'][^>]*>([^<]+)</td>"#), b)
                .or_else(|| first(rx!(r#"'\d+'\);">([^<>"]+)</a>"#), b)),
            None,
        );
        if rx!(r#"<form[^>]*action=["'][^"']*file_download"#).is_match(b) {
            return self.blocked(Error::Restricted);
        }
        self.direct(first(
            rx!(r#"["'](https?://[^/]+/file\.php[^<>"']*)["']"#),
            b,
        ))
    }
    fn ghost(&mut self, b: &str) -> Result<Option<Url>, Error> {
        if !b.contains(&format!("abuses?file={}", self.link.fid))
            || rx!(r">\s*File is deleted").is_match(b)
        {
            return Err(Error::NotFound);
        }
        self.info.name = self.link.fid.trim_start_matches('/').to_owned();
        self.metadata(
            first(rx!(r"<title>([^<>]+) — RGhost — file sharing</title>"), b),
            first(rx!(r#"<i class="nowrap">\(([^)]+)\)"#), b)
                .or_else(|| first(rx!(r"([\d.]+ ?(?:KB|MB|GB))"), b)),
        );
        let src = first(rx!(r#"["']([^"']*/download/[^<>"']*)["']"#), b);
        if src.is_none() && rx!(r#"id=["']password_field["']"#).is_match(b) {
            return self.blocked(Error::Restricted);
        }
        self.direct(src)
    }
    pub(super) fn cookie(&self, name: &str) -> Option<String> {
        let header = self.cookies.header_for(&self.link.url)?;
        header.to_str().ok()?.split(';').find_map(|s| {
            let (k, v) = s.trim().split_once('=')?;
            (k == name).then(|| v.to_owned())
        })
    }
    fn boxca(&mut self, b: &str) -> Result<Option<Url>, Error> {
        self.metadata(
            first(
                rx!(r#"<td class="detail-name">\s*<a [^>]+>([^<>]+)</a>"#),
                b,
            ),
            first(rx!(r#"class="detail-size"><span>[^<]*</span>([^<]+)"#), b),
        );
        if !self.download {
            return Ok(None);
        }
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-requested-with",
            HeaderValue::from_static("XMLHttpRequest"),
        );
        headers.insert(
            "x-csrftoken",
            header_value(&self.cookie("csrftoken").ok_or(Error::Protocol)?)?,
        );
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://www.boxca.com"),
        );
        headers.insert(header::REFERER, header_value(self.link.url.as_str())?);
        let mut bytes = [0; 12];
        getrandom::fill(&mut bytes).map_err(|_| Error::Io)?;
        let id: String = bytes
            .iter()
            .map(|v| {
                char::from(
                    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"
                        [usize::from(*v) % 62],
                )
            })
            .collect();
        let body = format!("dw_id={id}&file_code={}", self.link.fid);
        let (_, reply) = self.request(self.endpoint("/create_dw_link/")?, Some(body), headers)?;
        if !json(&reply)?.is_object() {
            return Err(Error::Protocol);
        }
        let name = safe_component(&decode(&self.info.name)).ok_or(Error::Protocol)?;
        let mut url = self.endpoint(&format!("/download/{id}/"))?;
        url.path_segments_mut()
            .map_err(|()| Error::Protocol)?
            .pop_if_empty()
            .push(&name);
        Ok(Some(url))
    }
    fn iron(&mut self) -> Result<Option<Url>, Error> {
        let (_, b) = self.page(self.endpoint(&format!(
            "https://ironfiles.net/api/fileInfo/file/{}",
            self.link.fid
        ))?)?;
        if b.contains("File with restricted access") {
            return Err(Error::Restricted);
        }
        let data = json(&b)?;
        if data["result"] != true && data["result"] != "true" {
            return Err(Error::NotFound);
        }
        data["filename"]
            .as_str()
            .ok_or(Error::Protocol)?
            .clone_into(&mut self.info.name);
        self.info.size = Some(
            super::number(&data["size"])
                .and_then(|v| v.checked_mul(1024))
                .ok_or(Error::Protocol)?,
        );
        self.blocked(Error::AccountRequired)
    }
    pub(super) fn direct(&self, src: Option<&str>) -> Result<Option<Url>, Error> {
        match src.filter(|s| !s.is_empty()) {
            Some(s) => self.target(s),
            None => self.blocked(Error::Protocol),
        }
    }
}
