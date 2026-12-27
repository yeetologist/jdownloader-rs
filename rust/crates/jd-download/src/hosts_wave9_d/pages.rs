use super::{Error, Url, Visit, first, links, rx, size, wait};

pub(super) fn errors(h: &str) -> Result<(), Error> {
    if rx!(r"<h3>Access Denied</h3>").is_match(h) {
        return Err(Error::AccountRequired);
    }
    if rx!(r"Free Video Limit Reached").is_match(h) {
        return Err(wait(10800));
    }
    if rx!(r"captcha_required|g-recaptcha|h-captcha|cf-turnstile|/cdn-cgi/challenge-platform/")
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
    if rx!(r"access denied|password required").is_match(h) {
        return Err(Error::Restricted);
    }
    Ok(())
}

impl Visit<'_> {
    pub(super) fn html(&mut self) -> Result<Option<Url>, Error> {
        let site = self.link.site;
        let id = self.link.fid.clone();
        match site {
            "offcloud.com" => return Err(Error::AccountRequired),
            _ if links::MET.contains(&site)
                || links::PERV.contains(&site) && self.link.url.path().starts_with("/scenes/") =>
            {
                return Err(Error::AccountRequired);
            }
            "pcloud.com" => return self.pcloud(&id),
            "photobucket.com" => return self.photo(&id),
            _ => {}
        }
        let h = self.page(self.link.url.clone())?;
        match site {
            "123pan.com" => self.pan(&h, &id),
            "paste2.org" | "pastebin.com" => self.paste(&h, &id),
            "myzuka.club" => self.song(&h, &id),
            "oxy.cloud" => self.oxy(&h, &id),
            "orf.at" => {
                let title =
                    first(rx!(r#"role="article">\s*<h1>([^<]+)"#), &h).ok_or(Error::Restricted)?;
                self.info.name = format!("{}.mp3", title.trim());
                let audio = first(rx!(r#"data-audio="(\d+)""#), &h).ok_or(Error::Protocol)?;
                let endpoint = format!(
                    "https://bits.orf.at/filehandler/static-api/json/current/data.json?file={audio}"
                );
                let data = self.page(Url::parse(&endpoint).map_err(|_| Error::Protocol)?)?;
                self.target(
                    first(rx!(r#""url"\s*:\s*"(https?[^"]+)"#), &data)
                        .ok_or(Error::Protocol)?
                        .replace("\\/", "/")
                        .as_str(),
                )
            }
            "nhentai.to" | "nhentai.xxx" => {
                let absolute =
                    rx!(r#"(https?://[^/"' ]+/galleries/\d+/\d+\.(?:jpe?g|webp|gif|png))"#);
                let relative = rx!(
                    r#"(?:data-src|src)\s*=\s*["']([^"']*/galleries/\d+/\d+\.(?:jpe?g|webp|gif|png))"#
                );
                let linked = rx!(r#"href="/g/\d+/\d+/?">\s*<img src="([^"]+)""#);
                let src = first(absolute, &h)
                    .or_else(|| first(linked, &h))
                    .or_else(|| first(relative, &h))
                    .ok_or(Error::Protocol)?;
                self.info.name = format!("{id}.{}", extension(src, "jpg"));
                self.target(src)
            }
            "missav.ws" => {
                if !h.contains(&format!("dvdId: '{id}'")) {
                    return Err(Error::NotFound);
                }
                let title = first(rx!(r"<title>([^<]+)"), &h).unwrap_or(&id);
                self.info.name = format!("{}.mp4", title.trim());
                self.unavailable(Error::Unsupported)
            }
            "motherless.xxx" => self.mother(&h, &id),
            "mydirtyhobby.com" => {
                let slug = self
                    .link
                    .url
                    .path()
                    .rsplit_once('/')
                    .ok_or(Error::Protocol)?
                    .1
                    .trim_start_matches(|c: char| c.is_ascii_digit())
                    .replace('-', " ");
                let title =
                    first(rx!(r#"class="page-title pull-left">([^<]+)"#), &h).unwrap_or(&slug);
                let user = first(
                    rx!(r#"class="fa fa-calendar fa-fw fa-dt"></i>.*?title="([^"]+)""#),
                    &h,
                );
                self.info.name = format!(
                    "{}{}.mp4",
                    user.map_or_else(String::new, |u| format!("{u} - ")),
                    title.trim()
                );
                self.unavailable(Error::AccountRequired)
            }
            "oncam.me" => self.oncam(&h, &id),
            "naughtyamerica.com" => {
                self.info.name = format!("{id}.mp4");
                self.target(
                    first(rx!(r#"file\s*:\s*"(https?[^"]+)""#), &h)
                        .ok_or(Error::AccountRequired)?,
                )
            }
            _ if links::PERV.contains(&site) => {
                self.info.name = format!("{}.mp4", id.replace('-', " "));
                self.target(
                    first(rx!(r#"(/trailers/[^<>"']+\.mp4)"#), &h).ok_or(Error::AccountRequired)?,
                )
            }
            _ => self.hosted(&h, &id),
        }
    }
    fn unavailable(&self, error: Error) -> Result<Option<Url>, Error> {
        if self.download { Err(error) } else { Ok(None) }
    }
    fn paste(&mut self, h: &str, id: &str) -> Result<Option<Url>, Error> {
        self.info.name = format!("{id}.txt");
        if self.link.site == "pastebin.com" {
            if h.contains("PostPasswordVerificationForm") {
                return Err(Error::Restricted);
            }
            if !h.contains(&format!("/report/{id}")) {
                errors(h)?;
                return Err(Error::NotFound);
            }
            return self.target(&format!("/dl/{id}"));
        }
        let Some(list) = first(
            rx!(r#"<ol class=["']highlight code["'][^>]*>(.*?)</ol>"#),
            h,
        ) else {
            errors(h)?;
            return Err(Error::Protocol);
        };
        let text = rx!(r#"id=['"]line-\d+['"]><div>([^<]+)</div>"#)
            .captures_iter(list)
            .filter_map(|c| c.get(1).map(|m| m.as_str()))
            .collect::<Vec<_>>()
            .join("\r\n");
        if text.is_empty() {
            return Err(Error::Protocol);
        }
        self.info.size = Some(text.len() as u64);
        self.post = Some(text);
        Ok(Some(self.link.url.clone()))
    }
    fn song(&mut self, h: &str, id: &str) -> Result<Option<Url>, Error> {
        if h.contains("Трек удален по просьбе правообладателя") {
            return Err(Error::NotFound);
        }
        self.info.name = format!(
            "{}.mp3",
            first(rx!(r"<h1>([^<]+)</h1>"), h).unwrap_or(id).trim()
        );
        self.info.size = first(rx!(r"(\d{1,2},\d{1,2})\s*Мб"), h)
            .and_then(|s| size(&format!("{s} MB"), Some(true)));
        if !self.download {
            return Ok(None);
        }
        if let Some(src) = first(rx!(r#""(/Song/dl/[^"]+)""#), h)
            .or_else(|| first(rx!(r#""(/Song/Download/[^"]+)""#), h))
            .or_else(|| first(rx!(r#""(/Song/Play/[^"]+)""#), h))
        {
            return self.target(src);
        }
        let data = self.page(
            self.link
                .url
                .join(&format!("/Song/GetPlayFileUrl/{id}"))
                .map_err(|_| Error::Protocol)?,
        )?;
        let src = first(rx!(r#""(https?[^"]+)""#), &data).ok_or(Error::Protocol)?;
        self.target(
            &serde_json::from_str::<String>(&format!("\"{src}\"")).map_err(|_| Error::Protocol)?,
        )
    }
    fn oxy(&mut self, h: &str, id: &str) -> Result<Option<Url>, Error> {
        if !h.contains(id) || !self.link.url.as_str().contains(id) {
            return Err(Error::NotFound);
        }
        if let Some(n) = first(
            rx!(r#"text_font_text text-block__text" data-reactid="19">[^<]*<b>([^<]+)"#),
            h,
        ) {
            n.trim().clone_into(&mut self.info.name);
        }
        if !self.download {
            return Ok(None);
        }
        let route = first(
            rx!(r"(/d/[a-z0-9]+/\d+/[a-f0-9]+|%2fd%2f[a-z0-9]+%2f\d+%2f[a-f0-9]+)"),
            h,
        )
        .ok_or(Error::Protocol)?;
        let route = percent_encoding::percent_decode_str(route)
            .decode_utf8()
            .map_err(|_| Error::Protocol)?;
        let next = self.link.url.join(&route).map_err(|_| Error::Protocol)?;
        let page = self.page(next)?;
        self.target(first(rx!(r"(/get/[a-f0-9]{22,})"), &page).ok_or(Error::Protocol)?)
    }
    fn oncam(&mut self, h: &str, id: &str) -> Result<Option<Url>, Error> {
        let slug = self
            .link
            .url
            .path()
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or(id)
            .replace('-', " ");
        let title = first(rx!(r#"class="content-title"[^>]*>([^<]+)"#), h).unwrap_or(&slug);
        self.info.name = format!("{}.mp4", title.trim());
        if h.contains("This video is private") {
            return self.unavailable(Error::AccountRequired);
        }
        let Some(raw) = first(rx!(r"var f\s*=\s*\[([^\]]+)\]"), h) else {
            return self.unavailable(Error::Protocol);
        };
        let mut url = self
            .link
            .url
            .join("/filev.php")
            .map_err(|_| Error::Protocol)?;
        let mut parts = raw.split(',');
        for key in ["id", "file_id", "server", "hash", "expire", "file"] {
            let v = parts
                .next()
                .ok_or(Error::Protocol)?
                .trim()
                .trim_matches(['\'', '"']);
            url.query_pairs_mut().append_pair(key, v);
        }
        self.target(url.as_str())
    }
    fn mother(&mut self, h: &str, id: &str) -> Result<Option<Url>, Error> {
        let removed = rx!(
            r"error-not-found|Violated Site Terms of Use|The page you're looking for cannot be found|You will be redirected to|The member has deleted the upload"
        );
        if removed.is_match(h) {
            return Err(Error::NotFound);
        }
        if rx!(r"subscribers? only|here.s another (?:image|video) instead|only downloadable for registered users|friends only")
            .is_match(h)
        {
            return Err(Error::AccountRequired);
        }
        if rx!(r"This video is being processed|This video will be available in").is_match(h) {
            return Err(Error::RateLimited(None));
        }
        let video = rx!(r#"mediatype\s*=\s*['"]video"#).is_match(h);
        self.info.resumable = video;
        let src = if video {
            let player = rx!(r#"addVariable\('file',\s*'([^']+)'"#);
            let hd = rx!(r#"(https?://[^/"']+\.motherlessmedia\.com/[^"']+?-720p\.(?:flv|mp4))"#);
            let media = rx!(r#"(https?://[^/"']+\.motherlessmedia\.com/[^"']+?\.(?:flv|mp4))"#);
            first(player,h).or_else(||first(hd,h)).or_else(||first(media,h))
        }else{
            let full = rx!(r#"(https?://(?:members\.motherless\.com/img/|[^/"']*motherlessmedia\.com/(?:images|dev\d+)/|s\d+\.motherless\.com/dev\d+/)[^"']+)"#);
            first(full,h).or_else(||first(rx!(r#"\?full">\s*<img src="([^"]+)""#),h))
        }.or_else(||first(rx!(r#"fileurl\s*=\s*['"]([^'"]+)"#),h)).ok_or(Error::NotFound)?;
        let ext = extension(src, if video { "mp4" } else { "jpg" });
        let title = first(rx!(r#"class="media-meta-title">\s*<h1>([^<]+)"#), h).map(str::trim);
        self.info.name = match title {
            Some(s) if s.to_ascii_lowercase().ends_with(&format!(".{ext}")) => s.to_owned(),
            Some(s) if !s.eq_ignore_ascii_case(id) => format!("{s}_ {id}.{ext}"),
            _ => format!("{id}.{ext}"),
        };
        self.target(src)
    }
    fn hosted(&mut self, h: &str, id: &str) -> Result<Option<Url>, Error> {
        if h.contains("was not found on this server") || h.contains("href=\"#sorting\"") {
            return Err(Error::NotFound);
        }
        let name = first(rx!(r"<title>([^<]+)"), h)
            .or_else(|| first(rx!(r"<h1[^>]*>([^<]+)"), h))
            .unwrap_or(id)
            .trim();
        self.info.name = format!("{}.mp4", name.trim_end_matches(".mp4"));
        let src = rx!(r#""(1080|720|480|360|240)p"\s*(?::|,\s*"url"\s*:)\s*"(http[^"]+)""#)
            .captures_iter(h)
            .filter_map(|c| Some((c.get(1)?.as_str().parse::<u16>().ok()?, c.get(2)?.as_str())))
            .max_by_key(|(q, _)| *q)
            .map(|(_, s)| s)
            .or_else(|| {
                first(
                    rx!(r#""(https?://[a-z0-9.-]+(?:movies|media)\.hostedtube\.com/[^"]+)""#),
                    h,
                )
            });
        if let Some(src) = src {
            return self.target(&src.replace("\\/", "/"));
        }
        if h.contains(".m3u8") || h.contains(".mpd") {
            return Err(Error::Unsupported);
        }
        Err(if h.contains("data-item=") {
            Error::Protocol
        } else {
            Error::NotFound
        })
    }
}
fn extension<'a>(src: &'a str, default: &'a str) -> &'a str {
    first(rx!(r"\.(jpe?g|gif|webp|png|mp4|flv)(?:[?#]|$)"), src).unwrap_or(default)
}
