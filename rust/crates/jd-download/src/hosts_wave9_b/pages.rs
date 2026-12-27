use super::{Duration, Error, Url, Value, Visit, first, rx, size, url_name, wait};

pub(super) fn errors(h: &str) -> Result<(), Error> {
    if rx!(r"captcha_required|g-recaptcha|h-captcha|cf-turnstile|/cdn-cgi/challenge-platform/")
        .is_match(h)
    {
        return Err(Error::CaptchaRequired);
    }
    if rx!(r"premium[- ]only|account required|login required|FormAdultViewAccepted|musisz być zalogowany").is_match(h) {
        return Err(Error::AccountRequired);
    }
    if let Some(n) = first(rx!(r"please wait\s+([0-9]+)\s+seconds"), h).and_then(|s| s.parse().ok())
    {
        return Err(wait(n));
    }
    if rx!(r"too many requests|rate limit exceeded|download limit reached").is_match(h) {
        return Err(Error::RateLimited(None));
    }
    if rx!(r"access denied|password required|pwd-protected|toNumbers\(").is_match(h) {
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
fn json(h: &str) -> Result<Value, Error> {
    serde_json::from_str(h).map_err(|_| Error::Protocol)
}
pub(super) fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str, Error> {
    v[k].as_str()
        .filter(|s| !s.is_empty())
        .ok_or(Error::Protocol)
}
fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}
fn stamp() -> String {
    format!(
        "0.{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
    )
}
impl Visit<'_> {
    pub(super) fn html(&mut self) -> Result<Option<Url>, Error> {
        let id = self.link.fid.clone();
        let u = self.link.url.clone();
        match self.link.site {
            "czechav.com" => Err(Error::AccountRequired),
            "gopro.com" if u.path().starts_with("/downloadpremium/") => Err(Error::AccountRequired),
            "gopro.com" => self.gopro(&id),
            "ctfile.com" => self.ctfile(&id),
            "cyberdrop.cr" if !u.host_str().is_some_and(|h| h.starts_with("fs")) => self.cyber(&id),
            "imageshack.com" => self.imageshack(&id),
            "cum.st" if u.host_str() != Some("cdn.cum.st") => Err(Error::Unsupported),
            "funimation.com" if !rx!(r"\.(mp4|srt)$").is_match(u.path()) => Err(Error::Unsupported),
            "fileconvoy.com"
            | "workers.dev"
            | "cdn.web-dl.eu.org"
            | "funimation.com"
            | "fastdownloader.42web.io"
            | "cum.st"
            | "cyberdrop.cr" => {
                self.info.name = url_name(id.rsplit('/').next().ok_or(Error::Protocol)?)
                    .ok_or(Error::Protocol)?;
                self.probe = true;
                self.target(u.as_str())
            }
            "hentai-foundry.com" => self.foundry(u, &id),
            site => {
                let h = self.page(u)?;
                match site {
                    "8tracks.com" if h.contains("doesn't exist") => Err(Error::NotFound),
                    "8tracks.com" if h.contains("private mode") => Err(Error::Restricted),
                    "8tracks.com" => Err(Error::Unsupported),
                    "imagenetz.de" => self.imagenetz(&h),
                    "chomikuj.pl" => self.chomik(&h, &id),
                    "freeviewmovies.com" => self.freeview(h, &id),
                    "imagefap.com" => self.imagefap(&h, &id),
                    "hentaidude.com" => self.dude(&h),
                    "facebook.com" => self.facebook(&h, &id),
                    _ => Err(Error::InvalidUrl),
                }
            }
        }
    }
    pub(super) fn api_json(&mut self, raw: &str) -> Result<Value, Error> {
        let u = self.link.url.join(raw).map_err(|_| Error::Protocol)?;
        let h = self.page(u)?;
        json(&h)
    }
    fn cyber(&mut self, id: &str) -> Result<Option<Url>, Error> {
        let v = self.api_json(&format!("https://api.cyberdrop.cr/api/file/info/{id}"))?;
        field(&v, "name")?.clone_into(&mut self.info.name);
        self.info.size = number(&v["size"]);
        if !self.download {
            return Ok(None);
        }
        let auth = self.api_json(field(&v, "auth_url")?)?;
        self.target(field(&auth, "url")?)
    }
    fn imageshack(&mut self, id: &str) -> Result<Option<Url>, Error> {
        let v = self.api_json(&format!(
            "https://api.imageshack.com/v2/images/{id}?next_prev_limit=0&related_images_limit=0"
        ))?;
        let r = &v["result"];
        if r["hidden"] == true || r["filename"].is_null() || !r["error"].is_null() {
            return Err(Error::NotFound);
        }
        let name = field(r, "filename")?;
        self.info.name = match (
            r["owner"]["username"].as_str(),
            r["album"]["title"].as_str(),
        ) {
            (Some(o), Some(a)) => format!("{o} - {a}_{name}"),
            (Some(s), None) | (None, Some(s)) => format!("{s}_{name}"),
            _ => name.to_owned(),
        };
        self.info.size = number(&r["filesize"]).and_then(|n| n.checked_mul(1024));
        self.probe = r["block_downloading"] == true;
        let src = field(r, "direct_link")?;
        if src.starts_with("http") || src.starts_with("//") {
            self.target(src)
        } else {
            self.target(&format!("https://{src}"))
        }
    }
    fn ctfile(&mut self, id: &str) -> Result<Option<Url>, Error> {
        let mut u =
            Url::parse("https://webapi.ctfile.com/getfile.php").map_err(|_| Error::Protocol)?;
        if let Some(t) = id.strip_prefix("tempdir-") {
            u.query_pairs_mut()
                .append_pair("path", "f")
                .append_pair("f", t)
                .append_pair("token", "false")
                .append_pair("r", &stamp());
        } else {
            if id.matches('-').count() == 2 {
                u.query_pairs_mut().append_pair("path", "f");
            }
            u.query_pairs_mut()
                .append_pair("f", id)
                .append_pair("ref", "");
        }
        let pass = self
            .link
            .url
            .query_pairs()
            .find(|(k, _)| k == "p")
            .map(|(_, p)| p)
            .unwrap_or_default();
        u.query_pairs_mut().append_pair("passcode", &pass);
        let v = self.api_json(u.as_str())?;
        match number(&v["code"]) {
            Some(200) => {}
            Some(403 | 404 | 503 | 504) => return Err(Error::NotFound),
            Some(401 | 423) => return Err(Error::Restricted),
            Some(429) => return Err(Error::RateLimited(None)),
            _ => return Err(Error::Protocol),
        }
        let f = &v["file"];
        field(f, "file_name")?.clone_into(&mut self.info.name);
        self.info.size = f["file_size"]
            .as_str()
            .and_then(|s| size(s, Some(true)))
            .or_else(|| number(&f["file_size"]));
        if !self.download {
            return Ok(None);
        }
        let seconds = number(&f["wait_seconds"]).ok_or(Error::Protocol)?;
        self.countdown(seconds)?;
        let mut next = u.join("/get_file_url.php").map_err(|_| Error::Protocol)?;
        let (user, file) = id.split_once('-').unwrap_or_default();
        let uid = number(&f["userid"]).map_or_else(|| user.to_owned(), |n| n.to_string());
        let fid = number(&f["file_id"]).map_or_else(
            || file.split('-').next().unwrap_or_default().to_owned(),
            |n| n.to_string(),
        );
        next.query_pairs_mut().extend_pairs([
            ("uid", uid.as_str()),
            ("fid", &fid),
            ("folder_id", "0"),
            ("share_id", ""),
            ("file_chk", field(f, "file_chk")?),
            (
                "start_time",
                &number(&f["start_time"]).ok_or(Error::Protocol)?.to_string(),
            ),
            ("wait_seconds", &seconds.to_string()),
            ("mb", "0"),
            ("app", "0"),
            ("acheck", "1"),
            ("verifycode", f["verifycode"].as_str().unwrap_or_default()),
            ("rd", &stamp()),
        ]);
        let r = self.api_json(next.as_str())?;
        if r["message"] == "require for verifycode" {
            return Err(wait(60));
        }
        if r["message"].is_string() {
            return Err(Error::Restricted);
        }
        let src = r["downurl"]
            .as_str()
            .filter(|s| s.starts_with("http"))
            .ok_or(Error::AccountRequired)?;
        if let Some(name) = r["file_name"].as_str() {
            name.clone_into(&mut self.info.name);
        }
        self.info.size = number(&r["file_size"]).or(self.info.size);
        self.target(src)
    }
    fn countdown(&self, n: u64) -> Result<(), Error> {
        if n > 120 {
            return Err(wait(n));
        }
        for _ in 0..n {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            self.api
                .pause(Duration::from_millis(if self.link.site == "imagenetz.de" {
                    1001
                } else {
                    1000
                }));
        }
        Ok(())
    }
    fn chomik(&mut self, h: &str, id: &str) -> Result<Option<Url>, Error> {
        if !h.contains(id) || h.contains("Nie znaleziono - błąd 404") {
            return Err(Error::NotFound);
        }
        og(h).unwrap_or(id).clone_into(&mut self.info.name);
        self.info.size = first(rx!(r#"class=["']fileSize["'][^>]*>([^<]+)"#), h)
            .and_then(|s| size(s, Some(true)));
        if !self.download {
            return Ok(None);
        }
        let token=first(rx!(r#"name=["']__RequestVerificationToken["']\s*type=["']hidden["']\s*value=["']([^"']+)"#),h).ok_or(Error::Unsupported)?;
        self.cookies
            .set_domain("chomikuj.pl", "cookiesAccepted", "1");
        let body = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("FileId", id)
            .append_pair("__RequestVerificationToken", token)
            .finish();
        let mut action = "DownloadContext";
        for _ in 0..3 {
            let u = Url::parse(&format!("https://chomikuj.pl/action/License/{action}"))
                .map_err(|_| Error::Protocol)?;
            let response = json(&self.form(&u, body.clone())?)?;
            let content = response["Content"].as_str().unwrap_or_default();
            if response["ContainsCaptcha"] == true
                || content.contains("DownloadNotLoggedCaptchaEntered")
            {
                return Err(Error::CaptchaRequired);
            }
            if content.contains("Nie masz w tej chwili uprawnień") {
                return Err(Error::NotFound);
            }
            errors(content)?;
            if let Some(name) = first(rx!(r#"class=["']windowFileName["'][^>]*>([^<]+)"#), content)
            {
                name.clone_into(&mut self.info.name);
            }
            if let Some(src) = response["redirectUrl"].as_str().filter(|s| !s.is_empty()) {
                return self.target(src);
            }
            action = if content.contains("/action/License/DownloadWarningAccept") {
                "DownloadWarningAccept"
            } else if content.contains("/action/License/Download") {
                "Download"
            } else {
                return Err(Error::AccountRequired);
            };
        }
        Err(Error::Protocol)
    }
    fn imagenetz(&mut self, h: &str) -> Result<Option<Url>, Error> {
        if h.contains("Diese Datei existiert nicht mehr")
            || !self.link.url.as_str().contains(&self.link.fid)
        {
            return Err(Error::NotFound);
        }
        let name = first(rx!(r#"class=["']dfname["']>([^<]+)"#), h)
            .or_else(|| first(rx!(r#"data-title=["']([^"']+)"#), h))
            .or_else(|| first(rx!(r#"class=["']ig-file-name["']>([^<]+)"#), h));
        self.info.size = first(
            rx!(r#"(?:<small>|ig-file-meta["']>)\s*([0-9.,]+\s*[a-z]+)"#),
            h,
        )
        .and_then(|s| size(s, Some(true)));
        if let Some(name) = name {
            name.clone_into(&mut self.info.name);
        } else if self.info.size.is_none() {
            return Err(Error::Protocol);
        }
        if !self.download {
            return Ok(None);
        }
        let gate;
        let body = if let Some(path) =
            first(rx!(r#"class=["']ig-gate-btn["']\s+href=["'](/[^"']+)"#), h)
        {
            gate = self.page(self.link.url.join(path).map_err(|_| Error::Protocol)?)?;
            &gate
        } else {
            h
        };
        let src = first(rx!(r#"["'](/files[^<>"']+)"#), body).ok_or(Error::Protocol)?;
        let seconds = first(rx!(r#"dlCD["']><span>([0-9]+)"#), body)
            .and_then(|v| v.parse().ok())
            .unwrap_or(3);
        self.countdown(seconds)?;
        self.target(src)
    }
}
