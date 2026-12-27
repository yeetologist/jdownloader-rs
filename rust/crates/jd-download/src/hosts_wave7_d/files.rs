use super::{
    Duration, Error, HeaderMap, HeaderValue, Url, Visit, first, header, json, rx, size, wait,
};

pub(super) fn ajax() -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    h.insert(
        header::ACCEPT,
        HeaderValue::from_static("application/json, text/javascript, */*; q=0.01"),
    );
    h
}
pub(super) fn media_error(site: &str, url: &Url, s: &str) -> Error {
    if site == "2shared.com" && s.contains("id=\"leMsg\"") {
        return wait(1800);
    }
    if matches!(site, "rarwp.com" | "xingyaodisk.com" | "expfile.com") {
        if let Some(n) =
            first(rx!(r"var\s+(?:seconds?_left|secs)\s*=\s*(\d+)"), s).and_then(|n| n.parse().ok())
        {
            return wait(n);
        }
        if url.path() == "/promo.php" {
            return wait(3600);
        }
    }
    if s.contains("g-recaptcha") {
        return Error::CaptchaRequired;
    }
    Error::Protocol
}
impl Visit<'_> {
    pub(super) fn resolve(&mut self) -> Result<Option<Url>, Error> {
        match self.link.site {
            "500px.com" => return self.photo(),
            "odrive.com" => return self.odrive(),
            "pscp.tv" => return self.broadcast(),
            "douyin.com" => return self.douyin(),
            "free-mp3-download.net" => return self.audio(),
            _ => {}
        }
        let (url, mut s) = self.page(self.link.url.clone())?;
        self.link.url = url;
        match self.link.site {
            "docworkspace.com" => self.workspace(&s),
            "secure-hold.net" => self.secure(&s),
            "wushare.com" => self.wushare(&s),
            "2shared.com" => self.shared(&s),
            "subscene.com" => self.subtitle(&s),
            "gaskrank.tv" => self.gaskrank(&s),
            "sextube-6.com" => self.player(&s),
            "docplayer.net" => {
                let slug =
                    first(rx!(r"/\d+-(.+)\.html"), &self.info.canonical).ok_or(Error::Protocol)?;
                self.info.name = format!("{}.pdf", slug.replace('-', " "));
                self.blocked(Error::CaptchaRequired)
            }
            "rarwp.com" | "xingyaodisk.com" => self.disk(&s),
            "expfile.com" => {
                if rx!(r#"window\.location\s*=\s*['"]down2-\d+\.html"#).is_match(&s) {
                    (self.link.url, s) =
                        self.page(self.endpoint(&format!("/down2-{}.html", self.link.fid))?)?;
                }
                self.expfile(&s)
            }
            _ => Err(Error::InvalidUrl),
        }
    }
    fn secure(&mut self, s: &str) -> Result<Option<Url>, Error> {
        if let Some(name) = first(rx!(r">\s*File Name\s*:\s*([^<]+)"), s) {
            name.clone_into(&mut self.info.name);
        }
        self.info.size = first(rx!(r">\s*File Size\s*:\s*([^<]+)"), s).and_then(|v| size(v, None));
        if !self.download {
            return Ok(None);
        }
        let sid = first(rx!(r#"var sid\s*=\s*['"]([a-z0-9]+)['"]"#), s).ok_or(Error::Protocol)?;
        self.target(&format!("/wget/dl/?key={}&sid={sid}", self.link.fid))
    }
    fn wushare(&mut self, s: &str) -> Result<Option<Url>, Error> {
        if rx!(r">\s*Page not found").is_match(s) {
            return Err(Error::NotFound);
        }
        if let Some(name) = first(rx!(r#"class="fn">([^<]+)"#), s) {
            name.clone_into(&mut self.info.name);
        }
        self.info.size = first(rx!(r#"class="cb">(\d+)"#), s).and_then(|v| v.parse().ok());
        if !self.download {
            return Ok(None);
        }
        let (_, body) = self.request(
            self.link.url.clone(),
            Some("action=free_download".to_owned()),
            ajax(),
        )?;
        let v = json(&body)?;
        Err(match v["status"].as_str() {
            Some("oversize") => Error::AccountRequired,
            Some("waiting") => Error::RateLimited(v["time"].as_u64().map(Duration::from_secs)),
            _ => Error::CaptchaRequired,
        })
    }
    fn disk(&mut self, s: &str) -> Result<Option<Url>, Error> {
        if rx!(r"404 File does not exist|<title>\s*文件已经被删除").is_match(s) {
            return Err(Error::NotFound);
        }
        if let Some(name) = first(rx!(r">\s*文件下载\s*:\s*([^<]+)"), s) {
            name.clone_into(&mut self.info.name);
            if let Some(ext) = first(rx!(r#"images/filetype_\d+/([a-z0-9]+)\.gif"#), s) {
                self.named(name, &format!(".{ext}"));
            }
        }
        self.info.size = first(rx!(r#"class="h4">\s*([^<]+)"#), s)
            .and_then(|v| size(&format!("{}b", v.trim()), None));
        if !self.download {
            return Ok(None);
        }
        let id = first(rx!(r"add_ref\((\d+)\)"), s).ok_or(Error::Protocol)?;
        self.address(&format!("action=load_down_addr5&file_id={id}"))
    }
    fn expfile(&mut self, s: &str) -> Result<Option<Url>, Error> {
        if !s.contains(&self.link.fid) {
            return Err(Error::NotFound);
        }
        if let Some(name) = first(rx!(r"<h2>\s*文件名：([^<]+)"), s) {
            name.clone_into(&mut self.info.name);
        }
        self.info.size = first(
            rx!(r#"文件大小：</span><span class="rightnone">([^<]+)"#),
            s,
        )
        .and_then(|v| size(v, None));
        if !self.download {
            return Ok(None);
        }
        self.address(&format!("action=load_down_addr1&file_id={}", self.link.fid))
    }
    fn address(&mut self, body: &str) -> Result<Option<Url>, Error> {
        let (url, s) = self.request(self.endpoint("/ajax.php")?, Some(body.to_owned()), ajax())?;
        if s.contains("account.php") || s.contains("vip.php") {
            return Err(Error::AccountRequired);
        }
        let href = if self.link.site == "expfile.com" {
            first(rx!(r#"(cd\.php[^"'<>\s]+)"#), &s)
        } else {
            first(
                rx!(r#"true\|.*?href=["'](https?://[^/]+/dl2\.php[^"']*)"#),
                &s,
            )
            .or_else(|| first(rx!(r#"true\|\s*<a href=["']([^"']+)"#), &s))
        }
        .or_else(|| first(rx!(r#"true\|(https?://[^<>"'\s]+)"#), &s))
        .ok_or_else(|| media_error(self.link.site, &url, &s))?;
        self.target(url.join(href).map_err(|_| Error::Protocol)?.as_str())
    }
    fn shared(&mut self, s: &str) -> Result<Option<Url>, Error> {
        if rx!(r#"The file link that you requested is not valid|var msg = '|/linkerror\.jsp"[^>]*id="dlBtn""#).is_match(s){return Err(Error::NotFound);}
        if first(rx!(r"(<form\b.*?</form>)"), s)
            .is_some_and(|f| f.contains("password") && !f.contains("paypal"))
        {
            first(rx!(r#"align="center">Download ([^<]+)"#), s)
                .ok_or(Error::Protocol)?
                .clone_into(&mut self.info.name);
            return self.blocked(Error::Restricted);
        }
        if self.download && s.contains("Your free download limit is over") {
            return Err(Error::RateLimited(
                first(rx!(r"wait <span>(\d+) minutes"), s)
                    .and_then(|n| n.parse::<u64>().ok())
                    .map(|m| Duration::from_secs(m.saturating_mul(60))),
            ));
        }
        first(rx!(r"<h1>(.*?)</h1>\s*download"), s)
            .or_else(|| first(rx!(r"<h2>(.*?)\sdownload</h2>"), s))
            .or_else(|| first(rx!(r"<title>(.*?)\s2shared - download</title>"), s))
            .ok_or(Error::Protocol)?
            .clone_into(&mut self.info.name);
        let raw = first(rx!(r"File size:</span>(.*?)&nbsp;"), s)
            .or_else(|| first(rx!(r"Loading image \((.*?)\)"), s))
            .ok_or(Error::Protocol)?;
        self.info.size = size(&raw.replace([',', '.'], ""), None);
        if !self.download {
            return Ok(None);
        }
        let src = rx!(
            r#"['"](https?://[a-z0-9]+\.2shared\.com/download/([^/]+)/[^'"]+\?tsid=[\w-]+)['"]"#
        )
        .captures_iter(s)
        .find(|c| c.get(2).is_some_and(|m| m.as_str() == self.link.fid))
        .and_then(|c| c.get(1))
        .map(|m| m.as_str())
        .or_else(|| first(rx!(r#"<div style="display:none" id="\w+">([^<]+)"#), s))
        .or_else(|| first(rx!(r#"window\.location\s*=\s*['"]([^'"]+)"#), s))
        .ok_or(Error::Protocol)?;
        self.target(src.trim())
    }
    fn subtitle(&mut self, s: &str) -> Result<Option<Url>, Error> {
        if rx!(r">An error occurred while processing your request|>Server Error|>Page Not Found<")
            .is_match(s)
            || s.contains("class=\"deleted\"") && !s.contains("mac")
        {
            return Err(Error::NotFound);
        }
        let raw = first(rx!(r"<strong>Release info[^<]*</strong>(.*?)</li>"), s)
            .or_else(|| first(rx!(r#"itemprop="name">([^<]+)"#), s))
            .ok_or(Error::Protocol)?;
        let mut name = raw
            .split("<div>")
            .map(str::trim)
            .find(|t| !t.is_empty())
            .ok_or(Error::Protocol)?
            .replace("</div>", "")
            .replace(['\r', '\n', '\t'], "");
        if let Some(lang) = first(rx!(r"/subtitles/[^/]+/([^/]+)/"), &self.info.canonical) {
            name = format!("{}_{lang}_{}", name.trim(), self.link.fid);
        }
        self.named(&name, ".zip");
        if !self.download {
            return Ok(None);
        }
        self.target(
            first(rx!(r#""(/subtitle/download\?mac=[^"]+)"#), s)
                .or_else(|| {
                    first(
                        rx!(r#"class="download">\s*<a href="(/subtitles?/[^"]+)"#),
                        s,
                    )
                })
                .ok_or(Error::Protocol)?,
        )
    }
}
