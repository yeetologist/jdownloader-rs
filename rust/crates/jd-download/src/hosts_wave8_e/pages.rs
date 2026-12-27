use super::{
    Error, HeaderMap, HeaderValue, Response, Url, Visit, first, header, header_value, hostweb,
    join, length, mime, rx, size, status, validate, wait,
};
use hostweb::text::url_name;

pub(super) fn errors(site: &str, url: &Url, s: &str) -> Result<(), Error> {
    let offline = match site {
        "groovesharing.com" => {
            url.as_str().contains("&code=DL_FileNotFound")
                || rx!(r"Your requested file is not found|No file found").is_match(s)
        }
        "2bay.org" | "byt.su" | "fil.su" => rx!(r">\s*File not available").is_match(s),
        "xyou.com" => !url.path().contains("/episode"),
        "7tv.de" => rx!(r"(?:Das|Leider ist das) Video (?:ist )?nicht mehr verfügbar").is_match(s),
        "dufile.com" => rx!(r"404 Not Found").is_match(s),
        "cliphunter.com" => {
            rx!(r"error/missing|404\.php").is_match(url.path())
                || rx!(r"Ooops, This Video is not available|This video was removed|<title></title>")
                    .is_match(s)
        }
        "load.to" => s.contains("Can't find file"),
        "welt.de" => rx!(r#""DreifaltigkeitLiveMarker"|"isLive"\s*:\s*true"#).is_match(s),
        "pornone.com" => rx!(r"This video (?:is|has been) deleted").is_match(s),
        _ => s.contains("notifications__item notifications__item-error"),
    };
    if offline {
        return Err(Error::NotFound);
    }
    match site {
        "groovesharing.com"
            if s.contains("Vous avez atteint la quantite maximum")
                || s.contains("groovesharing.com/limitsfree/") =>
        {
            Err(Error::RateLimited(None))
        }
        "groovesharing.com" if s.contains("AccessKey is expired") => Err(Error::Restricted),
        "load.to" if s.contains("file not exist") => Err(wait(1800)),
        "dl.free.fr" if url.path().contains("overload") => Err(wait(3600)),
        "dufile.com"
            if url.path() == "/two.html" || s.contains("普通用户只允许同时下载一个文件") =>
        {
            Err(wait(60))
        }
        "aventertainments.com" if url.path().to_lowercase().contains("login.aspx") => {
            Err(Error::AccountRequired)
        }
        _ => Ok(()),
    }
}
fn disposition(r: &Response) -> Option<String> {
    let s = r
        .headers()
        .get(header::CONTENT_DISPOSITION)?
        .to_str()
        .ok()?;
    first(rx!(r#"filename\*?=(?:UTF-8''|")?([^";]+)"#), s).and_then(url_name)
}
impl Visit<'_> {
    pub(super) fn request(
        &mut self,
        mut url: Url,
        mut post: Option<String>,
        ajax: bool,
    ) -> Result<(Url, Response), Error> {
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            validate(self.info.site, &url)?;
            let mut headers = HeaderMap::new();
            if self.link.url.origin() == url.origin() {
                headers.insert(header::REFERER, header_value(self.link.url.as_str())?);
            }
            if self.info.site == "xyou.com" && !url.path().contains("/episode/") {
                headers.insert(
                    header::REFERER,
                    HeaderValue::from_static("http://www.xyou.com/jwplayer.flash.swf"),
                );
            }
            if ajax {
                headers.insert(
                    "x-requested-with",
                    HeaderValue::from_static("XMLHttpRequest"),
                );
                headers.insert(
                    header::ACCEPT,
                    HeaderValue::from_static("application/json, text/javascript, */*; q=0.01"),
                );
            }
            let cookie = self.cookies.header_for(&url);
            let r = if let Some(body) = &post {
                self.api.post(&url, &headers, body.clone(), cookie)
            } else {
                self.api.get(&url, &headers, cookie)
            }
            .map_err(|_| Error::Network)?;
            self.cookies.absorb(&url, r.headers());
            status(&r, self.info.site)?;
            if let Some(next) = hostweb::redirect(r.status(), r.headers(), &url) {
                let next = next?;
                if !matches!(r.status().as_u16(), 307 | 308) {
                    post = None;
                } else if post.is_some() && url.origin() != next.origin() {
                    return Err(Error::InvalidUrl);
                }
                url = next;
                continue;
            }
            return Ok((url, r));
        }
        Err(Error::Protocol)
    }
    pub(super) fn page(
        &mut self,
        url: Url,
        post: Option<String>,
        ajax: bool,
    ) -> Result<(Url, String), Error> {
        let (url, r) = self.request(url, post, ajax)?;
        let s = hostweb::read_text(r)?;
        errors(self.info.site, &url, &s)?;
        Ok((url, s))
    }
    pub(super) fn probe(&mut self, url: Url) -> Result<Option<Url>, Error> {
        if rx!(r"\.(m3u[89]|mpd|f4m)$").is_match(url.path()) {
            return self.stream();
        }
        let sample = url.path().eq_ignore_ascii_case("/newdlsample.aspx");
        let (final_url, r) = self.request(url, None, false)?;
        if sample && final_url == self.link.url {
            return Err(Error::NotFound);
        }
        let kind = mime(&r);
        if kind.contains("mpegurl") || kind.contains("dash+xml") {
            return self.stream();
        }
        if kind.contains("html") || kind.contains("json") {
            errors(self.info.site, &final_url, &hostweb::read_text(r)?)?;
            return Err(Error::NotFound);
        }
        if matches!(
            self.info.site,
            "aventertainments.com" | "imgs.aventertainments.com"
        ) {
            self.info.name = disposition(&r)
                .or_else(|| final_url.path_segments()?.next_back().and_then(url_name))
                .ok_or(Error::Protocol)?;
        }
        self.info.size = length(&r);
        Ok(Some(final_url))
    }
    pub(super) fn stream(&self) -> Result<Option<Url>, Error> {
        if self.download {
            Err(Error::Unsupported)
        } else {
            Ok(None)
        }
    }
    pub(super) fn extract(&mut self) -> Result<Option<Url>, Error> {
        let mut url = self.link.url.clone();
        let site = self.info.site;
        match site {
            "wunschgutschein.de" | "wunschgutschein.at" => {
                url.set_host(Some(&format!("api.{site}")))
                    .map_err(|_| Error::InvalidUrl)?;
                self.info.name = format!(
                    "{}_{}.pdf",
                    self.link.fid,
                    self.link.key.rsplit('/').next().ok_or(Error::Protocol)?
                );
                return Ok(Some(url));
            }
            "vvvvid.it" => return Err(Error::Unsupported),
            "7tv.de" if url.host_str() == Some("7tvdecrypted.de") => return Err(Error::NotFound),
            "cliphunter.com" if url.host_str() == Some("cliphunterdecrypted.com") => {
                return Err(Error::Unsupported);
            }
            "cliphunter.com" => self.cookies.set_domain(site, "qchange", "h"),
            "dl.free.fr" => return self.free(url),
            "tv.nrk.no" => return self.nrk(&url),
            "aventertainments.com" | "imgs.aventertainments.com" => {
                self.cookies
                    .set_domain("aventertainments.com", "IPCountry", "EN");
                if rx!(r"\.m3u8$").is_match(url.path()) {
                    self.info.name.push_str(".mp4");
                    return self.stream();
                }
                if !url.path().eq_ignore_ascii_case("/ppv/new_detail.aspx") {
                    return self.probe(url);
                }
            }
            "xyou.com" if url.host_str() == Some("members.xyou.com") => {
                url.set_host(Some(site)).map_err(|_| Error::InvalidUrl)?;
            }
            "pornone.com" if url.path().starts_with("/embed/") => {
                url.set_path(&format!("/mature/x/{}", self.link.fid));
            }
            "load.to" if matches!(self.link.fid.as_str(), "news" | "imprint" | "faq") => {
                return Err(Error::NotFound);
            }
            _ => (),
        }
        let (base, s) = self.page(url, None, false)?;
        match site {
            "groovesharing.com" => self.groove(base, &s),
            "2bay.org" | "byt.su" | "fil.su" => self.bay(base, s),
            "dufile.com" | "load.to" => self.storage(&base, &s),
            _ => self.video(&base, &s),
        }
    }
    fn storage(&mut self, base: &Url, s: &str) -> Result<Option<Url>, Error> {
        if self.info.site == "dufile.com" {
            first(rx!(r#"class=["']title["']>([^<]+)</h2>"#), s)
                .ok_or(Error::Protocol)?
                .clone_into(&mut self.info.name);
            self.info.size = Some(
                first(rx!(r"文件大小：<b>([^<]+)"), s)
                    .and_then(|x| size(x, None))
                    .ok_or(Error::Protocol)?,
            );
            if !self.download {
                return Ok(None);
            }
            if let Some(n) = first(
                rx!(r#"id=["']down_interval_tag["'][^>]*>([0-9]+)</span>\s*分钟"#),
                s,
            )
            .and_then(|n| n.parse::<u64>().ok())
            {
                return Err(Error::RateLimited(Some(std::time::Duration::from_millis(
                    n.saturating_mul(60060),
                ))));
            }
            return Err(Error::CaptchaRequired);
        }
        let title = rx!(
            r"<title>\s*(?:Load\.to -)?\s*(?:Download of)?\s*([^<]+?)(?: // Load\.to)?</title>"
        );
        first(rx!(r#"id=["']filename["']>([^<]+)"#), s)
            .or_else(|| first(title, s))
            .or_else(|| first(rx!(r"Download file\s*:\s*<br/>\s*<h1>([^<]+)"), s))
            .ok_or(Error::Protocol)?
            .clone_into(&mut self.info.name);
        self.info.size = first(rx!(r"Size:\s*([\d.]+\s*[KMG]B)"), s).and_then(|x| size(x, None));
        if !self.download {
            return Ok(None);
        }
        if rx!(r"api\.recaptcha\.net|google\.com/recaptcha/api/|solvemedia\.com/papi/|g-recaptcha")
            .is_match(s)
            || base.query() == Some("e=3")
        {
            return Err(Error::CaptchaRequired);
        }
        let action = first(rx!(r#"(https?://s[0-9]+\.load\.to/\?t=[0-9]+)"#), s)
            .or_else(|| first(rx!(r#"<form method=["']post["'] action=["']([^"']+)"#), s))
            .ok_or(Error::Protocol)?;
        join(base, action).map(Some)
    }
    fn bay(&mut self, mut base: Url, mut s: String) -> Result<Option<Url>, Error> {
        if base.path().starts_with("/v/")
            && let Some(real) = first(
                rx!(r#"window\.document\.location=["'](https?://[^/]+/[a-f0-9]+)"#),
                &s,
            )
        {
            (base, s) = self.page(join(&base, real)?, None, false)?;
        }
        if let Some(name) = first(rx!(r"<title>([^<]+?) - [^:]{1,5}: "), &s)
            .or_else(|| first(rx!(r#"download\s*=\s*["']([^"']+)"#), &s))
        {
            name.clone_into(&mut self.info.name);
        }
        self.info.size = first(rx!(r"\[\s*([\d.]+ [KMG]B)\s*\]"), &s).and_then(|x| size(x, None));
        if !self.download {
            return Ok(None);
        }
        let intermediate =
            first(rx!(r"(/intersheel\.php\?id=[a-z0-9]+)"), &s).ok_or_else(|| wait(120))?;
        let (base, s) = self.page(join(&base, intermediate)?, None, false)?;
        let path = first(rx!(r#"name=["']urlfile["'][^>]*value=["']([^"']+)"#), &s)
            .or_else(|| first(rx!(r#"["']([^/"']+/db/[^"']+)"#), &s))
            .ok_or(Error::Protocol)?;
        if path.starts_with('/') || path.contains("://") {
            join(&base, path)
        } else {
            join(&base, &format!("https://{path}"))
        }
        .map(Some)
    }
    fn pause(&self, seconds: u64) -> Result<(), Error> {
        if seconds > 300 {
            return Err(wait(seconds));
        }
        for _ in 0..seconds {
            for ms in [250, 250, 250, 251] {
                if self.cancel.is_cancelled() {
                    return Err(Error::Cancelled);
                }
                self.api.pause(std::time::Duration::from_millis(ms));
            }
        }
        Ok(())
    }
    fn groove(&mut self, base: Url, s: &str) -> Result<Option<Url>, Error> {
        first(rx!(r#"class=["']remove-margin["']>([^<]+)</h\d+>"#), s)
            .ok_or(Error::Protocol)?
            .clone_into(&mut self.info.name);
        self.info.size = first(rx!(r"\(([\d.]+\s*[KMG]B)\)"), s).and_then(|x| size(x, None));
        if !self.download {
            return Ok(None);
        }
        let mut action = base;
        let mut post = Some("downloadverify=1&d=1".to_owned());
        for _ in 0..=3 {
            let (base, text) = self.page(action, post, true)?;
            if let Some(path) = first(
                rx!(r#"(https?://[^<>"'\s]+(?:getfile\.php\?|/file/|access_key=)[^<>"'\s]+)"#),
                &text,
            ) {
                let target = join(&base, path)?;
                validate(self.info.site, &target)?;
                let seconds = first(rx!(r"countdown\((\d+)\)"), &text)
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(35);
                self.pause(seconds)?;
                return Ok(Some(target));
            }
            (action, post) = verification(&base, &text)?;
        }
        Err(Error::Protocol)
    }
    fn free(&mut self, url: Url) -> Result<Option<Url>, Error> {
        let (base, r) = self.request(url, None, false)?;
        if r.headers().contains_key(header::CONTENT_DISPOSITION) {
            self.info.name = disposition(&r).unwrap_or_else(|| self.link.fid.clone());
            self.info.size = length(&r);
            return Ok(Some(base));
        }
        let mut s = hostweb::read_text(r)?;
        errors(self.info.site, &base, &s)?;
        first(rx!(r"Fichier</span>\s*([^<]+)"), &s)
            .ok_or(Error::NotFound)?
            .clone_into(&mut self.info.name);
        self.info.size = first(rx!(r"Taille</span>\s*([^<]+)"), &s).and_then(|x| size(x, None));
        if !self.download {
            return Ok(None);
        }
        let action = join(&base, "/getfile.pl")?;
        for _ in 0..3 {
            if s.contains("Trop de slots utilis") {
                return Err(Error::RateLimited(Some(std::time::Duration::from_millis(
                    600_600,
                ))));
            }
            if s.contains("Adyoulike.create") {
                return Err(Error::CaptchaRequired);
            }
            let file = first(rx!(r#"name=["']file["'][^>]*value=["']([^"']+)"#), &s)
                .ok_or(Error::Protocol)?;
            let body = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("file", file)
                .finish();
            self.pause(1)?;
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            let mut h = HeaderMap::new();
            h.insert(header::REFERER, header_value(base.as_str())?);
            let r = self
                .api
                .post(&action, &h, body, self.cookies.header_for(&action))
                .map_err(|_| Error::Network)?;
            self.cookies.absorb(&action, r.headers());
            status(&r, self.info.site)?;
            if let Some(next) = hostweb::redirect(r.status(), r.headers(), &action) {
                let next = next?;
                errors(self.info.site, &next, "")?;
                return Ok(Some(next));
            }
            s = hostweb::read_text(r)?;
        }
        Err(Error::RateLimited(None))
    }
}
fn verification(base: &Url, s: &str) -> Result<(Url, Option<String>), Error> {
    use scraper::{Html, Selector};
    let doc = Html::parse_document(s);
    let forms = Selector::parse("form").map_err(|_| Error::Protocol)?;
    let inputs = Selector::parse("input[name]").map_err(|_| Error::Protocol)?;
    for form in doc.select(&forms) {
        let mut data = url::form_urlencoded::Serializer::new(String::new());
        let mut found = false;
        for el in form.select(&inputs) {
            if let Some(name) = el.attr("name")
                && el.attr("disabled").is_none()
            {
                let value = el.attr("value").unwrap_or_default();
                found |= name == "downloadverify" && value == "1";
                data.append_pair(name, value);
            }
        }
        if found {
            let mut action = join(base, form.attr("action").unwrap_or_default())?;
            if action.origin() != base.origin() {
                return Err(Error::InvalidUrl);
            }
            if form
                .attr("method")
                .is_some_and(|m| m.eq_ignore_ascii_case("post"))
            {
                return Ok((action, Some(data.finish())));
            }
            action.set_query(Some(&data.finish()));
            return Ok((action, None));
        }
    }
    Err(Error::Protocol)
}
