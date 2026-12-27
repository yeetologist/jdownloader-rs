use super::{Error, Url, Visit, decode, first, hostweb, rx, size, wait};

pub(super) fn errors(h: &str) -> Result<(), Error> {
    if rx!(r#"class=["']head_error|<title>\s*(?:Error|无法找到该页)\s*</title>"#).is_match(h)
        || rx!(r">\s*(?:Page not found|Error<|404<|File not found|This NFO File was not found)")
            .is_match(h)
        || rx!(r">We can't find the file you're looking for|>Композиция (?:не найдена|удалена)")
            .is_match(h)
        || rx!(r"/img/(?:404-img|forbidden)\.png").is_match(h)
    {
        return Err(Error::NotFound);
    }
    if rx!(r"captcha_required|g-recaptcha|h-captcha|cf-turnstile|/cdn-cgi/challenge-platform/")
        .is_match(h)
    {
        return Err(Error::CaptchaRequired);
    }
    if rx!(r"premium[- ]only|account required|login required").is_match(h) {
        return Err(Error::AccountRequired);
    }
    if let Some(s) = first(rx!(r"please wait\s+([0-9]+)\s+seconds"), h).and_then(|s| s.parse().ok())
    {
        return Err(wait(s));
    }
    if rx!(r"too many requests|rate limit exceeded|download limit reached").is_match(h) {
        return Err(Error::RateLimited(None));
    }
    if rx!(r"access denied|password required").is_match(h) {
        return Err(Error::Restricted);
    }
    Ok(())
}
pub(super) fn bytes(raw: Option<&str>) -> Option<u64> {
    size(
        &decode(raw?)
            .replace('Г', "G")
            .replace('М', "M")
            .replace(['к', 'К'], "k")
            .replace(['Б', 'б'], "B"),
        Some(true),
    )
}
fn og(h: &str) -> Option<&str> {
    first(rx!(r#"property=["']og:title["']\s+content="([^"]+)""#), h)
}
impl Visit<'_> {
    pub(super) fn html(&mut self) -> Result<Option<Url>, Error> {
        let id = self.link.fid.clone();
        let mut u = self.link.url.clone();
        match self.link.site {
            "hostr.co" if rx!(r"^(apps|pricing|privacy|signin|signup|terms)$").is_match(&id) => {
                return Err(Error::NotFound);
            }
            "soundclick.com" => {
                u.query_pairs_mut().append_pair("popup", "true");
            }
            "72dj.com" => u.set_path(&format!("/play/{id}.htm")),
            "primemusic.ru" => {
                let host = u.host_str().ok_or(Error::InvalidUrl)?;
                if !host.starts_with("www.") {
                    u.set_host(Some(&format!("www.{host}")))
                        .map_err(|_| Error::InvalidUrl)?;
                }
            }
            "alphatv.gr" => {
                let args = first(rx!(r"(vid=[0-9]+.*?&showId=[0-9]+)"), u.as_str())
                    .ok_or(Error::NotFound)?;
                let endpoint = "https://www.alphatv.gr/ajax/Isobar.AlphaTv.Components.PopUpVideo.PopUpVideo.PlayMedia/";
                u = Url::parse(&format!("{endpoint}?{args}")).map_err(|_| Error::InvalidUrl)?;
            }
            _ => {}
        }
        let h = self.page(u)?;
        if self.link.url.path().contains("/error/notfound") || self.link.url.path() == "/index.php"
        {
            return Err(Error::NotFound);
        }
        match self.link.site {
            "lololyrics.com" => {
                let name = og(&h)
                    .ok_or(Error::Protocol)?
                    .trim()
                    .trim_start_matches("Free ")
                    .trim_end_matches(" (Download)");
                self.info.name = format!("{name}.mp3");
                let html = decode(&h);
                let re = rx!(r#"(/ftdownload\.php\?download&id=[0-9]+[^"'<>]*)"#);
                let src = re
                    .find_iter(&html)
                    .find(|m| {
                        m.as_str()
                            .split('&')
                            .any(|s| s.strip_prefix("id=") == Some(&id))
                    })
                    .map(|m| m.as_str())
                    .or_else(|| first(re, &html));
                self.target(src.ok_or(Error::Protocol)?)
            }
            "postimages.org" => self.postimage(&h),
            "soundclick.com" => self.soundclick(&h),
            "sfile.mobi" => self.sfile(&h),
            "72dj.com" => self.dj(h),
            "rufox.ru" => self.rufox(&h),
            "primemusic.ru" => {
                let name = first(
                    rx!(r#"<h2[^>]*>Слушать\s*([^<]+?)\s*(?:\.mp3|онлайн)</h2>"#),
                    &h,
                )
                .or_else(|| {
                    first(
                        rx!(r#"class="caption">\s*<h\d+[^>]*>([^<]+?)\s*(?:скачать песню)?</h"#),
                        &h,
                    )
                })
                .unwrap_or(&id);
                self.info.name = format!("{}.mp3", name.trim());
                self.info.size = bytes(first(rx!(r"<b>Размер:?</b>:?([^<]+)"), &h));
                if self.download {
                    self.prime_download()
                } else {
                    Ok(None)
                }
            }
            "alphatv.gr" => self.alpha(&h),
            "mixupload.org" => self.mix(&h),
            _ => self.storage(&h),
        }
    }
    fn storage(&mut self, h: &str) -> Result<Option<Url>, Error> {
        let src = match self.link.site {
            "nfomation.net" => {
                let src = first(rx!(r#"["'](/download/\d+/[^"'<>]+)["']"#), h);
                let leaf = src
                    .unwrap_or_else(|| self.link.url.path())
                    .rsplit('/')
                    .next()
                    .ok_or(Error::Protocol)?;
                self.info.name = hostweb::text::url_name(leaf).ok_or(Error::Protocol)?;
                src
            }
            "megafiles.io" => {
                first(rx!(r#"<h2 class="text-center"[^>]*>([^<]+)"#), h)
                    .or_else(|| {
                        first(
                            rx!(r#"File:\s*<span class="text-secondary"[^>]*>([^<]+)"#),
                            h,
                        )
                    })
                    .ok_or(Error::Protocol)?
                    .clone_into(&mut self.info.name);
                self.info.size = bytes(first(rx!(r"Download\s*\((\d+[^)]+)\)"), h));
                first(rx!(r#"["']([^"'<>]+/download)["']"#), h)
            }
            "hostr.co" => {
                first(rx!(r"<title>(?:Download\s*)?([^<]+?) - Hostr"), h)
                    .or_else(|| first(rx!(r#"class="filename">([^<]+)"#), h))
                    .ok_or(Error::Protocol)?
                    .clone_into(&mut self.info.name);
                self.info.size = bytes(first(rx!(r#"class="filesize">([^<]+)"#), h));
                if !self.download {
                    return Ok(None);
                }
                let path = first(rx!(r#"["'](/file/[^"'<>]+)["']"#), h).ok_or(Error::Protocol)?;
                let mut url = self.target(path)?.ok_or(Error::Protocol)?;
                url.query_pairs_mut().append_pair("warning", "on");
                return Ok(Some(url));
            }
            _ => {
                if !self.link.url.as_str().contains(&self.link.fid) {
                    return Err(Error::NotFound);
                }
                if let Some(name) = first(rx!(r"li>Name:\s*([^<]+)"), h) {
                    name.clone_into(&mut self.info.name);
                }
                self.info.size = bytes(first(rx!(r"li>Size:\s*([^<]+)"), h));
                let src = first(rx!(r"(/d/[a-z0-9]+/[a-z0-9]+)"), h);
                if self.download
                    && src.is_none()
                    && rx!(r"Download is temporarily unavailable").is_match(h)
                {
                    return Err(Error::RateLimited(None));
                }
                src
            }
        };
        self.media(src)
    }
    fn media(&self, src: Option<&str>) -> Result<Option<Url>, Error> {
        if !self.download {
            return Ok(None);
        }
        self.target(src.ok_or(Error::Protocol)?)
    }
    fn postimage(&mut self, h: &str) -> Result<Option<Url>, Error> {
        let src = first(rx!(r#"(https?://[^<>"'\s]+\?dl=1)["']"#), h);
        let title = first(
            rx!(r#"id="download"[^>]*title="\d+ x \d+ - ([a-z]+ [^"]+)""#),
            h,
        )
        .and_then(|s| s.split_once(' '));
        self.info.size = bytes(title.map(|(_, s)| s));
        if let Some(name) = first(rx!(r#"class="imagename">([^<]+)"#), h) {
            name.clone_into(&mut self.info.name);
            if let Some((ext, _)) = title {
                let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
                self.info.name = format!("{stem}.{}", ext.to_ascii_lowercase());
            }
        } else if src.is_none() && self.info.size.is_none() {
            return Err(Error::NotFound);
        } else {
            self.info.name.push_str(".jpg");
        }
        self.media(src)
    }
    fn sfile(&mut self, h: &str) -> Result<Option<Url>, Error> {
        let path = format!("/download/{}", self.link.fid);
        if !h.contains(&path) {
            return Err(Error::NotFound);
        }
        if let Some(name) = first(rx!(r"title\s*:\s*'Download ([^']+)'"), h).or_else(|| og(h)) {
            name.clone_into(&mut self.info.name);
        }
        self.info.size = bytes(first(rx!(r"Download File\s*\(([^)]+)\)"), h));
        if !self.download {
            return Ok(None);
        }
        let pre = rx!(r#"/download/[^"'<> ]+"#)
            .find_iter(h)
            .map(|m| m.as_str())
            .find(|s| s.starts_with(&path))
            .ok_or(Error::Protocol)?;
        let next = self.follow(pre)?;
        let mut src = first(rx!(r#"(/download/\d+/[^"'<> ]+)"#), &next)
            .ok_or(Error::Protocol)?
            .to_owned();
        if let Some(k) = first(rx!(r"'&k='\s*\+\s*'([a-f0-9]+)'"), &next) {
            src.push_str("&k=");
            src.push_str(k);
        }
        self.target(&src)
    }
}
