use super::{
    Entry, Error, HeaderMap, HeaderValue, Result, State, Url, absolute, header, is_container,
    on_domain, read_text, redirect, referer_headers, routes, rx,
};

pub(super) fn allowed(host: &str) -> bool {
    routes::family(host).is_some()
        || matches!(host, "a.4cdn.org" | "l.jav4you.com" | "r.jav4you.com")
        || on_domain(host, "ceskatelevize.cz")
        || on_domain(host, "ivysilani.cz")
}

impl State<'_> {
    fn internal(&self, url: &Url) -> bool {
        let Some(host) = url.host_str() else {
            return false;
        };
        routes::family(host) == Some(self.site)
            || match self.site {
                "boards.4chan.org" => host == "a.4cdn.org",
                "blog.jav4you.com" => matches!(host, "l.jav4you.com" | "r.jav4you.com"),
                "ceskatelevize.cz" => on_domain(host, "ivysilani.cz"),
                _ => false,
            }
    }
    fn headers(&self, url: &Url, post: Option<&str>) -> Result<HeaderMap> {
        let mut headers = HeaderMap::new();
        match self.site {
            "cd-vs.com" => {
                headers = referer_headers(&self.start);
                headers.insert(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("application/json"),
                );
            }
            "boards.4chan.org" => {
                headers.insert(header::USER_AGENT, HeaderValue::from_static("JDownloader"));
            }
            "btcut.io" => headers = referer_headers(&absolute("https://btcut.io/")?),
            "ceskatelevize.cz" if url.host_str() == Some("api.ceskatelevize.cz") => {
                headers = referer_headers(&absolute("https://player.ceskatelevize.cz/")?);
                headers.insert(
                    header::ORIGIN,
                    HeaderValue::from_static("https://player.ceskatelevize.cz"),
                );
                headers.insert("x-device", HeaderValue::from_static("web"));
                headers.insert("x-geoip-country", HeaderValue::from_static("cz"));
            }
            "comunidadmontepinar.es" if url.path() == "/token" => {
                headers.insert(
                    header::ORIGIN,
                    HeaderValue::from_static("https://comunidadmontepinar.es"),
                );
            }
            _ => (),
        }
        if let Some(data) = post {
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static(if data.starts_with('{') {
                    "application/json"
                } else {
                    "application/x-www-form-urlencoded"
                }),
            );
            if matches!(self.site, "btcut.io" | "camvault.xyz") {
                headers.insert(
                    "x-requested-with",
                    HeaderValue::from_static("XMLHttpRequest"),
                );
            }
        }
        Ok(headers)
    }

    pub(super) fn get(&mut self, url: Url) -> Result<String> {
        self.fetch(url, None)?
            .map(|(_, b)| b)
            .ok_or(Error::Protocol)
    }
    pub(super) fn post(&mut self, url: Url, data: String) -> Result<String> {
        self.fetch(url, Some(data))?
            .map(|(_, b)| b)
            .ok_or(Error::Protocol)
    }
    pub(super) fn fetch(
        &mut self,
        mut url: Url,
        mut post: Option<String>,
    ) -> Result<Option<(Url, String)>> {
        for _ in 0..8 {
            self.check()?;
            if self.full() || self.pages >= self.options.max_pages {
                return Err(Error::Unsupported);
            }
            if !self.internal(&url)
                || url.scheme() != "https"
                || url.port().is_some()
                || url.password().is_some()
                || !url.username().is_empty()
            {
                return Err(Error::Restricted);
            }
            self.pages += 1;
            let headers = self.headers(&url, post.as_deref())?;
            let cookie = self.cookies.header_for(&url);
            let response = if let Some(data) = &post {
                self.api.post(&url, &headers, data.clone(), cookie)
            } else {
                self.api.get(&url, &headers, cookie)
            }
            .map_err(|_| Error::Network)?;
            self.cookies.absorb(&url, response.headers());
            if let Some(secs) = crate::retry::response_delay(&response) {
                return Err(Error::RateLimited(Some(std::time::Duration::from_secs(
                    secs,
                ))));
            }
            let code = response.status().as_u16();
            if let Some(to) = redirect(response.status(), response.headers(), &url) {
                let next = absolute(to?.as_str())?;
                if !matches!(code, 307 | 308) {
                    post = None;
                }
                if post.is_some() && next.origin() != url.origin() {
                    return Err(Error::Restricted);
                }
                if !self.internal(&next)
                    || self.site == "clicka.cc"
                    || self.site == "byte.to" && url.path() == "/go.php"
                    || matches!(self.site, "catcut.net" | "bluemediafiles.com")
                        && !is_container(&next)
                {
                    if !matches!(
                        self.site,
                        "clicka.cc"
                            | "catcut.net"
                            | "bluemediafiles.com"
                            | "byte.to"
                            | "burningseries.ac"
                            | "camshowdownload.com"
                            | "blog.jav4you.com"
                            | "btcut.io"
                    ) {
                        return Err(Error::Restricted);
                    }
                    self.push(Entry::new(next));
                    return Ok(None);
                }
                url = next;
                continue;
            }
            let body = read_text(response)?;
            check(self.site, code, &body)?;
            return Ok(Some((url, body)));
        }
        Err(Error::Protocol)
    }
}

fn check(site: &str, code: u16, b: &str) -> Result<()> {
    if code == 429
        || rx!(r"^Rate limit reached|Versuche es in wenigen Minuten nochmals|too many requests")
            .is_match(b)
    {
        return Err(Error::RateLimited(None));
    }
    if matches!(code, 404 | 410)
        || site == "clictune.com" && code == 403
        || site == "blogger.com" && code != 200
        || offline(site, b)
    {
        return Err(Error::NotFound);
    }
    if code == 401 {
        return Err(Error::AccountRequired);
    }
    if code < 400
        && matches!(
            site,
            "boards.4chan.org" | "civitai.com" | "ceskatelevize.cz"
        )
        && b.trim_start().starts_with(['{', '['])
    {
        return Ok(());
    }
    if rx!(r"login required|please log in|account required|premium only").is_match(b) {
        return Err(Error::AccountRequired);
    }
    if rx!(r#"type\s*=\s*["']?password|password required"#).is_match(b) {
        return Err(Error::PasswordRequired);
    }
    let captcha = rx!(
        r#"(?x)g-recaptcha|h-captcha|cf-turnstile|securimage_show|name=["']download_form
        |["']sitekey["']\s*:\s*["'][^"']+|["']captcha["']\s*:\s*true"#
    );
    if captcha.is_match(b) {
        return Err(Error::CaptchaRequired);
    }
    if code == 403 {
        return Err(Error::Restricted);
    }
    if code >= 400 {
        return Err(Error::Network);
    }
    Ok(())
}

fn offline(site: &str, b: &str) -> bool {
    match site {
        "clictune.com"=>rx!(r">\s*The link has been removed").is_match(b),
        "camvault.xyz"=>rx!(r">\s*The video you have tried to access does no").is_match(b),
        "chauthanh.info"=>rx!(r"Licensed, no download available|No files available for this series|Removed due to licensed|The series information was not found").is_match(b),
        "burningseries.ac"=>rx!(r">\s*(?:Seite|Serie) nicht gefunden|>\s*Startseite\s*</h2>|hoster-player deactivated").is_match(b),
        "byte.to"|"canna-power.to"=>rx!(r"Es existiert kein (?:Eintrag|Upload)").is_match(b),
        "mat6tube.com"|"noodlemagazine.com"|"exporntoons.net"=>rx!(r">\s*(?:An error has occurred|Попробуйте еще раз)").is_match(b),
        "blog.jav4you.com"=>rx!(r">\s*Not Found<").is_match(b),
        _=>false,
    }
}
