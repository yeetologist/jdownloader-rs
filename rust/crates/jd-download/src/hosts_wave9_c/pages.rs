use super::{Error, Url, Value, Visit, first, links, rx, size, url_name, wait};

pub(super) fn errors(h: &str) -> Result<(), Error> {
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
    if h.contains("File not found in DB") {
        return Err(Error::NotFound);
    }
    if h.contains("too many or too often downloads") {
        let hours = first(rx!(r"wait for (\d+)hrs automatic amnesty"), h)
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(1);
        return Err(Error::RateLimited(Some(std::time::Duration::from_millis(
            hours.saturating_mul(3_603_600),
        ))));
    }
    if h.contains("huge and large files are available to download in local network only") {
        return Err(wait(1800));
    }
    if rx!(r"access denied|password required").is_match(h) {
        return Err(Error::Restricted);
    }
    Ok(())
}

use base64::{Engine, engine::general_purpose::STANDARD};
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) fn json(h: &str) -> Result<Value, Error> {
    serde_json::from_str(h).map_err(|_| Error::Protocol)
}
pub(super) fn parse(s: &str) -> Result<Url, Error> {
    Url::parse(s).map_err(|_| Error::Protocol)
}
pub(super) fn leaf(u: &Url) -> Result<String, Error> {
    u.path_segments()
        .and_then(|mut p| p.next_back())
        .and_then(url_name)
        .ok_or(Error::Protocol)
}
fn base64(s: &str) -> Result<String, Error> {
    let s = percent_encoding::percent_decode_str(s)
        .decode_utf8()
        .map_err(|_| Error::Protocol)?;
    let bytes = STANDARD
        .decode(s.as_bytes())
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(s.as_bytes()))
        .map_err(|_| Error::Protocol)?;
    String::from_utf8(bytes).map_err(|_| Error::Protocol)
}
impl Visit<'_> {
    pub(super) fn html(&mut self) -> Result<Option<Url>, Error> {
        let site = self.link.site;
        let mut u = self.link.url.clone();
        let id = self.link.fid.clone();
        match site {
            "iwara.tv" => return self.iwara(&id),
            d if links::peer(d).is_some() => return self.peertube(&id),
            "livedrive.com" => return self.live(&id),
            "koofr.net" => return self.koofr(&id),
            "megacrypter.noestasinvitado.com" => return self.mega(&id),
            "kemono.cr" | "coomer.st" | "pawchive.pw"
                if !u.path().starts_with("/data/") && !u.path().starts_with("/thumbnail/data/") =>
            {
                return self.kemono();
            }
            "libgen.li" => {
                if !matches!(
                    u.host_str(),
                    Some("libgen.vg" | "libgen.la" | "libgen.gl" | "llhlf.com")
                ) {
                    u.set_host(Some(site)).map_err(|_| Error::Protocol)?;
                }
                if u.path() == "/get.php" || u.path().starts_with("/comics/") {
                    return self.target(u.as_str());
                }
            }
            d if links::jules(d) && !u.path().starts_with("/dl/") => {
                u.set_host(Some(&format!("www.{site}")))
                    .map_err(|_| Error::Protocol)?;
                u.set_path(&u.path().replacen("/members/", "/trial/", 1));
            }
            "instagram.com" | "kamababax.com" | "kink.com" | "liteapks.com" | "majorgeeks.com"
            | "meocloud.pt" => {}
            _ => {
                self.info.name = leaf(&u)?;
                return self.target(u.as_str());
            }
        }
        let h = self.page(u)?;
        match site {
            "liteapks.com" => self.apk(&h),
            "meocloud.pt" => self.meo(&h),
            "libgen.li" => self.libgen(&h, &id),
            "majorgeeks.com" => {
                self.info.name = id.replace(',', "_");
                let path = first(
                    rx!(r#"["']/?(index\.php\?ct=files&action=download[^"']+)"#),
                    &h,
                );
                if path.is_none() && !h.contains("restore download") {
                    return Err(Error::NotFound);
                }
                if !self.download {
                    return Ok(None);
                }
                self.target(&format!("/{}", path.ok_or(Error::Unsupported)?))
            }
            _ => self.video(&h, &id),
        }
    }
    fn apk(&mut self, h: &str) -> Result<Option<Url>, Error> {
        let src = if let Some(src) = first(rx!(r#"href=["'](https?://[^"']+)["']\s+download\b"#), h)
        {
            src.to_owned()
        } else if let Some(data) = first(rx!(r#"data-link=["'](aHR0[^"']+)"#), h) {
            let mut src = base64(data)?;
            if !src.contains('?') {
                let expiry = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_err(|_| Error::Protocol)?
                    .as_secs()
                    + 10800;
                src.push_str("?token=");
                src.push_str(&STANDARD.encode(STANDARD.encode(expiry.to_string())));
            }
            src
        } else {
            return Err(Error::Protocol);
        };
        let target = self.target(&src)?;
        self.info.name = leaf(target.as_ref().ok_or(Error::Protocol)?)?;
        self.info.size = first(rx!(r#"id=["']download-size-label["'][^>]*>\(([^)]+)\)"#), h)
            .and_then(|s| {
                if s.ends_with(['M', 'm']) {
                    size(&format!("{s}b"), None)
                } else {
                    size(s, None)
                }
            });
        Ok(target)
    }
    fn live(&mut self, id: &str) -> Result<Option<Url>, Error> {
        let user = first(
            rx!(r"^/portal/public-shares/([^/]+)/"),
            self.link.url.path(),
        )
        .ok_or(Error::Protocol)?
        .to_owned();
        let decoded = base64(id)?;
        if !rx!(r"^[a-z0-9_-]+$").is_match(&decoded) {
            return Err(Error::InvalidUrl);
        }
        let data=json(&self.page(parse(&format!("https://public.livedrive.com/portal/account/sharing/withme/{user}/files/{decoded}?includePublicShares=true&includePrivateShares=false"))?)?)?;
        if data["deleted"] == true {
            return Err(Error::NotFound);
        }
        data["name"]
            .as_str()
            .ok_or(Error::Protocol)?
            .clone_into(&mut self.info.name);
        self.info.size = data["size"].as_u64();
        self.target(&format!("https://public.livedrive.com/webservice/accounts/-1/sharing/withme/{user}/content/file/{decoded}"))
    }
    fn koofr(&mut self, id: &str) -> Result<Option<Url>, Error> {
        let path = links::koofr_path(&self.link.url).ok_or(Error::Protocol)?;
        let decoded = percent_encoding::percent_decode_str(path)
            .decode_utf8()
            .map_err(|_| Error::Protocol)?;
        let name = decoded
            .rsplit('/')
            .next()
            .filter(|s| !matches!(*s, "" | "." | ".."))
            .ok_or(Error::InvalidUrl)?;
        name.clone_into(&mut self.info.name);
        let mut u = parse(&format!(
            "https://app.koofr.net/content/links/{id}/files/get"
        ))?;
        u.path_segments_mut()
            .map_err(|()| Error::Protocol)?
            .push(name);
        u.set_query(Some(&format!("path={path}")));
        self.link.url = parse(&format!("https://app.koofr.net/links/{id}"))?;
        Ok(Some(u))
    }
    fn meo(&mut self, h: &str) -> Result<Option<Url>, Error> {
        if h.is_empty() && self.info.size.is_some() {
            return self.target(self.link.url.as_str());
        }
        if rx!(r#"class="(?:error type404|no_link_available)""#).is_match(h) {
            return Err(Error::NotFound);
        }
        if rx!(r#"name=["']passwd["']"#).is_match(h) {
            return Err(Error::Restricted);
        }
        let name = first(
            rx!(r#"/dl/zipdir/[a-z0-9-]+/.*?/([^"/?]+)\?(?:public|download)="#),
            h,
        )
        .or_else(|| first(rx!(r#"class="pick_file" value="/([^"]+)""#), h));
        if let Some(n) = name {
            self.info.name = url_name(n).ok_or(Error::Protocol)?;
        }
        if let Some(src) = first(rx!(r#""(https?://[^/"]+/dl/[^"]+)""#), h) {
            return self.target(src);
        }
        let id = first(rx!(r"^/link/([^/]+)"), self.link.url.path()).ok_or(Error::Protocol)?;
        let mut u = parse(&format!(
            "https://cld.pt/dl/download/{id}?public={id}&download=true"
        ))?;
        u.path_segments_mut()
            .map_err(|()| Error::Protocol)?
            .push(name.ok_or(Error::Unsupported)?);
        Ok(Some(u))
    }
    fn libgen(&mut self, h: &str, id: &str) -> Result<Option<Url>, Error> {
        let author = first(rx!(r"author\s*=\s*\{([^}]+)\}"), h);
        let series = first(rx!(r"series\s*=\s*\{([^}]+)\}"), h);
        let title = first(rx!(r"title\s*=\s*\{([^}]+)\}"), h);
        self.info.name = match (author, series, title) {
            (Some(a), Some(s), Some(t)) => format!("{a} - {s} - {t}"),
            (Some(a), None, Some(t)) => format!("{a} - {t}"),
            (_, _, Some(t)) | (_, Some(t), None) => t.to_owned(),
            _ => first(rx!(r"ed2k://\|file\|([^|]+)\|\d+\|"), h)
                .map_or_else(|| format!("{id}.pdf"), str::to_owned),
        };
        self.info.size = first(rx!(r"\((\d+) B\)"), h).and_then(|s| s.parse().ok());
        if let Some(book) = first(rx!(r"book:\{(\d+)"), h) {
            let original = self.link.url.clone();
            let api=original.join(&format!("/json.php?object=f&fields=Title,Author,MD5,id,extension,year,filesize,locator&addkeys=*&ids={book}")).map_err(|_|Error::Protocol)?;
            let data = json(&self.page(api)?)?;
            self.link.url = original;
            let entry = data
                .as_array()
                .and_then(|a| a.first())
                .or_else(|| data.as_object()?.values().next())
                .ok_or(Error::NotFound)?;
            if entry["md5"]
                .as_str()
                .is_some_and(|value| !value.eq_ignore_ascii_case(id))
            {
                return Err(Error::Protocol);
            }
            let name = entry["locator"]
                .as_str()
                .and_then(|s| s.rsplit('\\').next())
                .filter(|s| !s.is_empty())
                .unwrap_or(id);
            name.clone_into(&mut self.info.name);
            if let Some(ext) = entry["extension"].as_str().filter(|s| !s.is_empty()) {
                let ext = format!(".{ext}");
                if !name.ends_with(&ext) {
                    self.info.name.push_str(&ext);
                }
            }
            self.info.size = entry["filesize"]
                .as_u64()
                .or_else(|| entry["filesize"].as_str()?.parse().ok());
        }
        if !self.download {
            return Ok(None);
        }
        let re =
            rx!(r#"<a\s+href\s*=\s*["']((?:https?://[^/]+)?/?get\.php\?md5=[a-f0-9]{32}[^"']*)"#);
        if let Some(src) = first(re, h) {
            return self.target(src);
        }
        if self.link.url.path() == "/ads.php" {
            return Err(Error::Protocol);
        }
        let more = self.page(
            self.link
                .url
                .join(&format!("/ads.php?md5={id}"))
                .map_err(|_| Error::Protocol)?,
        )?;
        self.target(first(re, &more).ok_or(Error::Protocol)?)
    }
}
