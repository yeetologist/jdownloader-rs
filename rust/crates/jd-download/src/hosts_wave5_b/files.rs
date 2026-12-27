use super::{
    Error, HeaderMap, HeaderValue, Url, Value, Visit, first, header, json, number, rx, string, wait,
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

impl Visit<'_> {
    fn api_json(&mut self, path: &str, body: Option<Value>) -> Result<Value, Error> {
        let url = self.link.url.join(path).map_err(|_| Error::InvalidUrl)?;
        let mut headers = HeaderMap::new();
        if body.is_some() {
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
        }
        let (_, text) = self.request(url, body.map(|v| v.to_string()), headers)?;
        serde_json::from_str(&text).map_err(|_| Error::Protocol)
    }

    pub(super) fn prime(&mut self) -> Result<Option<Url>, Error> {
        let secret = std::env::var("JD_PRIMEPLUS_CLIENT_SECRET").map_err(|_| Error::Unsupported)?;
        let body = json!({
            "grant_type":"client_credentials",
            "client_id":"pp_web_app",
            "client_secret":secret
        });
        let auth = self.api_json("https://api.primeplus.pro/v1/auth/token", Some(body))?;
        for (cookie, field) in [
            ("accessToken", "access_token"),
            ("refreshToken", "refresh_token"),
        ] {
            self.cookies
                .set_domain("api.primeplus.pro", cookie, string(&auth[field])?);
        }
        let path = format!("https://api.primeplus.pro/v1/files/{}", self.link.fid);
        let data = self.api_json(&path, None)?;
        if data["isDeleted"] == true {
            return Err(Error::NotFound);
        }
        string(&data["name"])?.clone_into(&mut self.info.name);
        self.info.size = number(&data["size"]);
        if !self.download {
            return Ok(None);
        }
        if data["isAvailableForFree"] != true {
            return Err(Error::AccountRequired);
        }
        let captcha = std::env::var("JD_PRIMEPLUS_CAPTCHA").map_err(|_| Error::CaptchaRequired)?;
        let mut url = Url::parse(&format!("{path}/download")).map_err(|_| Error::InvalidUrl)?;
        url.query_pairs_mut().extend_pairs([
            ("captchaType", "invisibleReCaptcha"),
            ("captchaValue", captcha.as_str()),
            ("guestSpeed", "false"),
            ("referer", ""),
            ("days", "90"),
        ]);
        let mut result = self.api_json(url.as_str(), None)?;
        if let Some(seconds) = number(&result["timeRemain"]) {
            self.countdown(seconds)?;
            if string(&result["downloadUrl"]).is_err() {
                result = self.api_json(&format!("{path}/download?referer=&days=90"), None)?;
            }
        }
        self.target(string(&result["downloadUrl"])?)
    }

    pub(super) fn filedo(&mut self) -> Result<Option<Url>, Error> {
        let data = self.api_json(
            "https://api.filedo.net/file/multiple",
            Some(json!([self.link.fid])),
        )?;
        let row = data
            .as_array()
            .ok_or(Error::Protocol)?
            .iter()
            .find(|v| v["fileId"] == self.link.fid)
            .ok_or(Error::NotFound)?;
        if number(&row["fileStatus"]) != Some(1) {
            return Err(Error::NotFound);
        }
        string(&row["fileName"])?.clone_into(&mut self.info.name);
        self.info.size = number(&row["fileSize"]);
        self.blocked(if row["hasCaptcha"] == true {
            Error::CaptchaRequired
        } else {
            Error::Unsupported
        })
    }

    pub(super) fn drive(&mut self) -> Result<Option<Url>, Error> {
        let path = format!(
            "https://web.opendrive.com/api/file/info.json/{}",
            self.link.fid
        );
        let (_, text) = self.request(
            Url::parse(&path).map_err(|_| Error::InvalidUrl)?,
            None,
            ajax(),
        )?;
        let data: Value = serde_json::from_str(&text).map_err(|_| Error::Protocol)?;
        string(&data["Name"])?.clone_into(&mut self.info.name);
        self.info.size = number(&data["Size"]);
        if !self.download {
            return Ok(None);
        }
        let src = string(&data["DownloadLink"])?;
        if !src.eq_ignore_ascii_case("n/a") {
            return self.target(src);
        }
        let (url, html) = self.page(self.link.url.clone())?;
        self.link.url = url;
        let src = first(
            rx!(r#"["'](https?://[^/]+/api/v[0-9]+/download/file\.json/[^"'<>]+)"#),
            &html,
        )
        .or_else(|| first(rx!(r#"<a class="[^"]*download" href="([^"]+)"#), &html))
        .or_else(|| {
            first(
                rx!(r#"["']((?:https?://[^/]+/files/|/download/)[^"'<>]+)"#),
                &html,
            )
        });
        self.target(src.ok_or(Error::Protocol)?)
    }

    pub(super) fn vine(&mut self) -> Result<Option<Url>, Error> {
        let data = self.api_json(
            &format!("https://archive.vine.co/posts/{}.json", self.link.fid),
            None,
        )?;
        self.info.name = format!(
            "{}.mp4",
            string(&data["description"])
                .unwrap_or(&self.link.fid)
                .trim()
        );
        self.target(string(&data["videoUrl"])?)
    }

    fn countdown(&self, seconds: u64) -> Result<(), Error> {
        if seconds >= 180 {
            return Err(wait(seconds));
        }
        for _ in 0..seconds {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            self.api.pause(std::time::Duration::from_millis(1001));
        }
        Ok(())
    }

    pub(super) fn tropic(&mut self, html: &str) -> Result<Option<Url>, Error> {
        if rx!(r"File size:\s*</span>").is_match(html) {
            return Err(Error::NotFound);
        }
        if let Some(name) = first(rx!(r"<h2>([^<]+)<span"), html) {
            name.trim().clone_into(&mut self.info.name);
        }
        self.info.size = first(rx!(r"File size:\s*([^<]+)"), html).and_then(super::pages::bytes);
        if !self.download {
            return Ok(None);
        }
        let fid = first(rx!(r#"fileid=["']([0-9]+)"#), html).ok_or(Error::Protocol)?;
        let url = self
            .link
            .url
            .join("/files/time/")
            .map_err(|_| Error::InvalidUrl)?;
        let (_, text) = self.request(url, Some(format!("id={fid}")), ajax())?;
        let data: Value = serde_json::from_str(&text).map_err(|_| Error::Protocol)?;
        if !string(&data["response"]["status"])?.eq_ignore_ascii_case("success") {
            return Err(Error::RateLimited(None));
        }
        if html.contains("captcha.php?download_uid") {
            return Err(Error::CaptchaRequired);
        }
        let uid = string(&data["uid"])?;
        self.countdown(
            first(rx!(r"<count>\s*([0-9]+)"), html)
                .and_then(|s| s.parse().ok())
                .unwrap_or(60),
        )?;
        let mut url = self
            .link
            .url
            .join("/files/download/")
            .map_err(|_| Error::InvalidUrl)?;
        url.query_pairs_mut().append_pair("uid", uid);
        Ok(Some(url))
    }
}
