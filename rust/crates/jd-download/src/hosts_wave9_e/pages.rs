use super::{Error, Url, Value, Visit, first, rx, size, wait};

pub(super) fn errors(h: &str) -> Result<(), Error> {
    if rx!(r"captcha_required|g-recaptcha|h-captcha|cf-turnstile|/cdn-cgi/challenge-platform/")
        .is_match(h)
    {
        return Err(Error::CaptchaRequired);
    }
    if rx!(r"premium[- ]only|account required|login required|file too big for guests|age verification required|your country requires age verification|av-verification").is_match(h) {
        return Err(Error::AccountRequired);
    }
    if let Some(n) = first(rx!(r"please wait\s+([0-9]+)\s+seconds"), h).and_then(|s| s.parse().ok())
    {
        return Err(wait(n));
    }
    if rx!(r"too many requests|rate limit exceeded|download limit reached").is_match(h) {
        return Err(Error::RateLimited(None));
    }
    if rx!(r"access denied|password required|restricted-button|this game is restricted|profile/private-lock").is_match(h) {
        return Err(Error::Restricted);
    }
    Ok(())
}

impl Visit<'_> {
    pub(super) fn html(&mut self) -> Result<Option<Url>, Error> {
        let id = self.link.fid.clone();
        match self.link.site {
            "pluralsight.com" => self.clip(&id),
            "redgifs.com" => self.redgifs(&id),
            "ronemo.com" => self.ronemo(&id),
            "swisstransfer.com" => self.swiss(&id),
            "srf.ch" | "rts.ch" | "rsi.ch" | "rtr.ch" | "swissinfo.ch" => self.srf(&id),
            site if super::links::portal(site) && self.link.url.path().starts_with("/trailer/") => {
                self.trailer(&id)
            }
            "tvnow.de" => Err(Error::Unsupported),
            "pornhub.com" | "pornozavr.net" | "romhustler.org" | "spankbang.com"
            | "stileproject.com" | "pornrabbit.com" | "suicidegirls.com" => {
                let h = self.page(self.link.url.clone())?;
                match self.link.site {
                    "pornhub.com" => self.photo(&h, &id),
                    "romhustler.org" => self.rom(&h, &id),
                    "spankbang.com" => self.spank(&h, &id),
                    "suicidegirls.com" => {
                        self.info.name = format!(
                            "{}.mp4",
                            first(rx!(r#"<h2 class="title">(?:SuicideGirls:\s*)?([^<]+)"#), &h)
                                .or_else(|| first(
                                    rx!(r"/videos/\d+/([^/]+)"),
                                    self.link.url.path()
                                ))
                                .unwrap_or(&id)
                        );
                        if self.download {
                            Err(Error::AccountRequired)
                        } else {
                            Ok(None)
                        }
                    }
                    "pornozavr.net" => {
                        let title = first(rx!(r"^/video-\d+-(.+)\.html$"), self.link.url.path())
                            .ok_or(Error::InvalidUrl)?;
                        self.info.name = format!("{}.mp4", title.replace('-', " ").trim());
                        match first(
                            rx!(r#"property=["']og:video:url["']\s+content=["']([^"']+)"#),
                            &h,
                        ) {
                            Some(src) => self.target(src),
                            None if self.download => Err(Error::NotFound),
                            None => Ok(None),
                        }
                    }
                    _ => self.stile(h, &id),
                }
            }
            _ => Err(Error::AccountRequired),
        }
    }
    fn photo(&mut self, h: &str, id: &str) -> Result<Option<Url>, Error> {
        if rx!(r"photo has been removed|gif has been removed|page not found|content unavailable")
            .is_match(h)
        {
            return Err(Error::NotFound);
        }
        if self.link.url.path().starts_with("/photo/") {
            let src = first(rx!(r#"centerImageVid[^>]*>\s*<source src="([^"]+)"#), h)
                .or_else(|| first(rx!(r#"photoImageSection[^>]*>.*?<img src="([^"]+)"#), h))
                .or_else(|| first(rx!(r#"twitter:image:src"\s+content="([^"]+)"#), h))
                .ok_or(Error::NotFound)?;
            self.info.name = format!("{id}.{}", extension(src, "png"));
            self.target(src)
        } else {
            let title = first(rx!(r#"data-gif-title\s*=\s*"([^"]+)"#), h)
                .or_else(|| first(rx!(r"<title>\s*(.*?)\s*(?:&#124;|\|)"), h))
                .filter(|s| !s.contains("view_video.php"));
            let src = [rx!(r#"data-webm="([^"]+)"#), rx!(r#"data-gif="([^"]+)"#)]
                .iter()
                .find_map(|re| {
                    re.captures_iter(h)
                        .filter_map(|c| c.get(1))
                        .map(|m| m.as_str())
                        .find(|s| s.contains(id))
                })
                .ok_or(Error::NotFound)?;
            let base = title.map_or_else(|| id.to_owned(), |t| format!("{t}_{id}"));
            self.info.name = format!("{base}.{}", extension(src, "webm"));
            self.target(src)
        }
    }
    fn stile(&mut self, mut h: String, id: &str) -> Result<Option<Url>, Error> {
        if self.link.url.path().starts_with("/embed/") {
            let path = first(rx!(r"(/video/[a-z0-9_-]+-\d+\.html)"), &h)
                .filter(|s| s.ends_with(&format!("-{id}.html")))
                .ok_or(Error::NotFound)?;
            h = self.page(self.referer.join(path).map_err(|_| Error::Protocol)?)?;
        }
        if rx!(r"404 Error Page|video_removed_dmca\.jpg|error.>We're sorry").is_match(&h) {
            return Err(Error::NotFound);
        }
        let path = self.referer.path();
        let title = first(rx!(r"/video/(.+)-\d+\.html"), path)
            .or_else(|| first(rx!(r"/videos/\d+/([^/]+)"), path))
            .unwrap_or(id);
        self.info.name = format!("{}.mp4", title.replace('-', " ").trim());
        let src = first(
            rx!(r#"<source\s+src=["']([^"']+)["'][^>]*type=["']video/mp4"#),
            &h,
        )
        .or_else(|| first(rx!(r#"var desktopFile\s*=\s*['"]([^'"]+)"#), &h))
        .or_else(|| first(rx!(r#""file"\s*:\s*"([^"]+)"#), &h));
        match src {
            Some(s) => self.target(s),
            None if h.contains("VISIT OFFICIAL SITE") && h.contains("sponsor") => {
                Err(Error::AccountRequired)
            }
            None if h.contains("function/0/") || h.contains(".m3u8") => Err(Error::Unsupported),
            None if !self.download => Ok(None),
            None => Err(Error::Protocol),
        }
    }
    fn rom(&mut self, h: &str, id: &str) -> Result<Option<Url>, Error> {
        if rx!(r"404 - Page got lost|This is a ESA protected rom|Administrators only").is_match(h) {
            return Err(Error::NotFound);
        }
        let title = first(rx!(r#"<h1 [^>]*itemprop="name"[^>]*>([^<]+)"#), h).unwrap_or(id);
        let path =
            first(rx!(r#"href=["'](/roms/(?:file|download)/[^"']+)"#), h).ok_or(Error::Protocol)?;
        let data = self.page(self.referer.join(path).map_err(|_| Error::Protocol)?)?;
        let c = rx!(r#"<a href="(https?://dl\.[^/]+/files/guest/[^"]+)">([^<]*) - \((\d+[^)]+)\)"#)
            .captures(&data)
            .ok_or(Error::Protocol)?;
        self.info.name = format!("{title}_1_{}", c[2].trim());
        self.info.size = size(&c[3], None);
        self.target(&c[1])
    }
    fn stream_data(&mut self, h: &str) -> Result<Option<Value>, Error> {
        if let Some(data) = first(rx!(r"var stream_data\s*=\s*(\{.*?\})"), h)
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .filter(|v| v.as_object().is_some_and(|m| !m.is_empty()))
        {
            return Ok(Some(data));
        }
        let Some(key) = first(rx!(r#"data-streamkey\s*=\s*"([^"]+)""#), h) else {
            return Ok(None);
        };
        let endpoint = self
            .referer
            .join("/api/videos/stream")
            .map_err(|_| Error::Protocol)?;
        let cookies = self.cookies.header_for(&endpoint);
        let csrf = cookies
            .as_ref()
            .and_then(|s| s.to_str().ok())
            .and_then(|s| first(rx!(r"(?:^|;\s*)sb_csrf_session=([^;]+)"), s));
        let mut headers = super::HeaderMap::new();
        headers.insert("x-requested-with", super::header_value("XMLHttpRequest")?);
        if let Some(token) = csrf {
            headers.insert("x-csrftoken", super::header_value(token)?);
        }
        let body = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("data", "0")
            .append_pair("id", key)
            .append_pair("sb_csrf_session", csrf.unwrap_or("null"))
            .finish();
        let s = self.request(endpoint, headers, Some(body))?;
        serde_json::from_str(&s)
            .map(Some)
            .map_err(|_| Error::Protocol)
    }
    fn spank(&mut self, h: &str, id: &str) -> Result<Option<Url>, Error> {
        if rx!(r"video (?:has been |was )?(?:removed|deleted|not found)|this video is (?:no longer available|private|under review)|este vídeo já não está disponível|video_removed_page").is_match(h) {
            return Err(Error::NotFound);
        }
        let title = first(rx!(r#""name"\s*:\s*"([^"]+)"#), h)
            .or_else(|| first(rx!(r#"<h1\s+title="([^"]+)"#), h))
            .unwrap_or(id);
        let uploader = first(rx!(r#"href="/profile/([^/"]+)" class="ul""#), h)
            .map(|s| format!("{s} - "))
            .unwrap_or_default();
        let data = self.stream_data(h)?;
        let requested = self
            .link
            .url
            .query_pairs()
            .find(|(k, _)| k == "quality")
            .map(|(_, v)| v);
        for q in ["4k", "1080p", "720p", "480p", "320p", "240p"] {
            if requested.as_deref().is_some_and(|v| v != q) {
                continue;
            }
            let src = data
                .as_ref()
                .and_then(|v| v[q].as_str().or_else(|| v[q][0].as_str()))
                .or_else(|| {
                    rx!(r#""stream_url_([a-z0-9]+)"\s*:\s*"([^"]+)"#)
                        .captures_iter(h)
                        .find(|c| &c[1] == q)?
                        .get(2)
                        .map(|m| m.as_str())
                });
            if let Some(s) = src.filter(|s| !s.is_empty()) {
                self.info.name = format!("{uploader}{title}_{q}.mp4");
                return self.target(&s.replace("\\/", "/"));
            }
        }
        if h.contains("m3u8") || data.as_ref().is_some_and(|v| !v["m3u8"].is_null()) {
            Err(Error::Unsupported)
        } else {
            Err(Error::Protocol)
        }
    }
}
pub(super) fn extension<'a>(s: &'a str, default: &'a str) -> &'a str {
    first(rx!(r"\.(webm|mp4|gif|jpe?g|png|webp)(?:[?#]|$)"), s).unwrap_or(default)
}
