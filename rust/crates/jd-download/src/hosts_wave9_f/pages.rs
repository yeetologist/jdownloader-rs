use super::{Error, Url, Visit, first, rx, wait};

pub(super) fn errors(h: &str) -> Result<(), Error> {
    let deleted = rx!(
        r#"This video doesn.t exist|Was deleted by user|This video was deleted|VIDEO NOT AVAILABLE|Video: No Video|We.re sorry, the content titled|class="player"[^>]*>\s*Deleted"#
    );
    if deleted.is_match(h) {
        return Err(Error::NotFound);
    }
    if h.contains("This video is not ready yet") {
        return Err(wait(1800));
    }
    if rx!(r"prove you are a human|captcha_required|g-recaptcha|h-captcha|cf-turnstile|/cdn-cgi/challenge-platform/")
        .is_match(h)
    {
        return Err(Error::CaptchaRequired);
    }
    if rx!(r"premium[- ]only|account required|login required").is_match(h) {
        return Err(Error::AccountRequired);
    }
    if let Some(n) = first(rx!(r"please wait\s+([0-9]+)\s+seconds"), h).and_then(|s| s.parse().ok())
    {
        return Err(wait(n));
    }
    if rx!(r"too many requests|rate limit exceeded|download limit reached").is_match(h) {
        return Err(Error::RateLimited(None));
    }
    if rx!(r"esiblocked|error_country_block|copyright_error|access denied|password required")
        .is_match(h)
    {
        return Err(Error::Restricted);
    }
    Ok(())
}

pub(super) fn og(h: &str) -> Option<&str> {
    first(
        rx!(r#"(?:property|name)=["']og:title["']\s+content=["']([^"']+)"#),
        h,
    )
}
impl Visit<'_> {
    pub(super) fn html(&mut self) -> Result<Option<Url>, Error> {
        let url = self.link.url.clone();
        let path = url.path();
        let h = url.host_str().ok_or(Error::InvalidUrl)?;
        let site = self.link.site;
        match site {
            "21members.com" | "x-art.com" => return Err(Error::AccountRequired),
            "udemy.com" if path.starts_with("/lecture_id/") => return Err(Error::AccountRequired),
            "xhamster.com" if h.starts_with("faphouse") => return Err(Error::AccountRequired),
            "wesendit.com" => return self.transfer_link(),
            "mtv.com" => return self.mtv(),
            "zdf.de" if path.contains("hinweis_fsk") => return Err(Error::Restricted),
            "zdf.de" if rx!(r"\.(?:xml|vtt)$").is_match(path) => {
                self.info.resumable = false;
                self.info.max_chunks = 1;
            }
            "x.com"
                if h.ends_with(".twimg.com")
                    && !rx!(r"\.vmap$").is_match(path)
                    && !path.starts_with("/v/") =>
            {
                let mut target = url.clone();
                if url.query().is_none() && rx!(r"\.(?:jpe?g|png)(?::large)?$").is_match(path) {
                    target.set_path(&format!("{}:orig", path.trim_end_matches(":large")));
                }
                self.info.name = self
                    .link
                    .fid
                    .trim_end_matches(":large")
                    .trim_end_matches(":orig")
                    .to_owned();
                if let Some((_, ext)) = url.query_pairs().find(|(k, _)| k == "format")
                    && !self.info.name.contains('.')
                {
                    self.info.name.push('.');
                    self.info.name.push_str(&ext);
                }
                return self.target(target.as_str());
            }
            "vk.ru" => {
                self.info.resumable =
                    path.starts_with("/video") || rx!(r"\.mp[34]$").is_match(path);
                if !path.starts_with("/video") {
                    self.info.max_chunks = 1;
                }
                if rx!(r"^[cp]s[a-z0-9-]+\.").is_match(h) {
                    return self.target(url.as_str());
                }
            }
            _ => {}
        }
        if site == "zdf.de" || site == "vsco.co" && self.link.fid.contains('.') {
            return self.target(url.as_str());
        }
        let page = self.page(url)?;
        match site {
            "up2img.com" => self.image(&page),
            "vk.ru" => self.vk(&page),
            "vsco.co" => self.vsco(&page),
            "xxxbunker.com" => self.bunker(&page),
            "x.com" => self.twitter(&page),
            _ => self.video(&page),
        }
    }
    fn bunker(&mut self, h: &str) -> Result<Option<Url>, Error> {
        let page = if let Some(src) = first(rx!(r#"rel=["']canonical["']\s+href=["']([^"']+)"#), h)
            && self.link.url.path().matches('/').count() == 2
        {
            self.page(self.link.url.join(src).map_err(|_| Error::InvalidUrl)?)?
        } else {
            h.to_owned()
        };
        let id = first(rx!(r"/(?:embed|player)/(\d+)"), &page)
            .or_else(|| first(rx!(r"^/(?:embed|player)/(\d+)$"), self.link.url.path()))
            .ok_or(Error::NotFound)?;
        let slug = self.link.url.path().trim_matches('/').replace('-', " ");
        self.info.name = format!("{}.mp4", og(&page).unwrap_or(&slug));
        if !self.download {
            return Ok(None);
        }
        let player = self.page(
            self.link
                .url
                .join(&format!("/player/{id}"))
                .map_err(|_| Error::Protocol)?,
        )?;
        self.source(&player)
    }
    fn video(&mut self, h: &str) -> Result<Option<Url>, Error> {
        let site = self.link.site;
        if self.link.url.path().starts_with("/search/")
            || site == "pornxs.com" && og(h).is_none() && !h.contains("video__movie")
        {
            return Err(Error::NotFound);
        }
        let fallback = first(rx!(r"/video/(.+)-\d+\.html$"), self.link.url.path())
            .unwrap_or(&self.link.fid)
            .replace('-', " ");
        let title = first(
            rx!(r#""videoEntity"\s*:\s*\{[^{}]*?"title"\s*:\s*"([^"]+)"#),
            h,
        )
        .or_else(|| og(h))
        .or_else(|| first(rx!(r#"content-heading["']>\s*<h1>([^<]+)"#), h))
        .or_else(|| first(rx!(r#"vertical-align: middle["']>([^<]+)"#), h))
        .or_else(|| first(rx!(r#"title:\s*["']([^"']+)"#), h))
        .or_else(|| {
            first(
                rx!(r"<title>\s*([^<]+?)(?: - (?:pornsteep|vidxporn)\.com| Video )?</title>"),
                h,
            )
        })
        .unwrap_or(&fallback)
        .trim();
        let ext = if h.contains(".flv") && matches!(site, "vidxporn.com" | "pornsteep.com") {
            ".flv"
        } else {
            ".mp4"
        };
        self.info.name = if title.ends_with(ext) || site == "videowood.tv" && title != fallback {
            title.to_owned()
        } else {
            format!("{title}{ext}")
        };
        if site == "xchina.co" || h.contains("videoplayer.vevo.com/embed/embedded") {
            return if self.download {
                Err(Error::Unsupported)
            } else {
                Ok(None)
            };
        }
        if !self.download && matches!(site, "videowood.tv" | "pornxs.com") {
            return Ok(None);
        }
        if site == "udemy.com" {
            let src = first(
                rx!(r#"(https?://(?:www\.)?udemy\.com/embed/video/[^"']+)"#),
                h,
            )
            .ok_or(Error::Protocol)?;
            let body = self.page(Url::parse(src).map_err(|_| Error::Protocol)?)?;
            return self.target(
                first(
                    rx!(r#""file"\s*:\s*"([^"]+)"\s*,\s*"label"\s*:\s*"720p"#),
                    &body,
                )
                .ok_or(Error::Protocol)?,
            );
        }
        if matches!(site, "pornsteep.com" | "vidxporn.com")
            && !h.contains("<source")
            && let Some(src) = first(rx!(r#"["']([^"']*/embed/[^"']+)["']"#), h)
        {
            let body = self.page(self.link.url.join(src).map_err(|_| Error::Protocol)?)?;
            return self.source(&body);
        }
        self.source(h)
    }
    fn source(&self, h: &str) -> Result<Option<Url>, Error> {
        let body = h.replace("\\/", "/");
        if self.link.site == "xhamster.com" {
            return self.hamster(h);
        }
        let source = rx!(
            r#"(?:addVariable\("file",\s*|["']?file["']?\s*:\s*|<source\s+src=|clip:\s*\{[^}]*url:\s*)["']([^"']+)"#
        );
        let direct = rx!(
            r#"(?:loc=|v=|["']url["']\s*:\s*["'])(https?://[^"'<>\s]+?\.(?:mp4|flv))(?:&amp;|["'])"#
        );
        let cdn = rx!(
            r#"["'](https?://(?:hwcdn\.net/|hw-videos\.worldstarhiphop\.com/u/vid/)[^"']+)["']"#
        );
        let src = first(rx!(r#"config-final-url=["']([^"']+)"#), &body)
            .or_else(|| first(source, &body))
            .or_else(|| first(direct, &body))
            .or_else(|| first(cdn, &body));
        match src {
            Some(s) => self.target(s),
            None if body.contains(".m3u8")
                || body.contains(".mpd")
                || body.contains("eval(function") =>
            {
                Err(Error::Unsupported)
            }
            None => Err(Error::Protocol),
        }
    }
}
