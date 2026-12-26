use super::{
    Error, Flow, HeaderMap, HeaderValue, Host, Method, Page, Url, Value, decode, first, form,
    header, join, json, json_body, number, rx, safe_component, string,
};

impl Flow<'_> {
    pub(super) fn request(
        &mut self,
        method: Method,
        target: &str,
        headers: &HeaderMap,
    ) -> Result<Page, Error> {
        let url = if target.is_empty() {
            self.link.url.clone()
        } else {
            join(&self.link.url, target)?
        };
        let p = self.web.page_with_headers(method, &url, headers)?;
        if matches!(p.status, 404 | 410) || (p.status == 500 && self.link.host == Host::Gfy) {
            return Err(Error::Missing);
        }
        if rx!(r"cf-chl-|challenge-platform|invalid captcha|score too low:|captcha wasn't entered correctly|fill the captcha").is_match(&p.body){return Err(Error::Captcha)}
        if let Some(err) = restriction(&p.body) {
            return Err(err);
        }
        match p.status {
            200..=299 | 425 => Ok(p),
            401 => Err(Error::Account),
            403 => Err(Error::Refused),
            500..=599 => Err(Error::Unavailable(300)),
            _ => Err(Error::Request),
        }
    }
    pub(super) fn ajax(&mut self, method: Method, target: &str) -> Result<Page, Error> {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-requested-with",
            HeaderValue::from_static("XMLHttpRequest"),
        );
        self.request(method, target, &headers)
    }
    fn query(&mut self, target: &str, body: Option<&Value>) -> Result<Value, Error> {
        let mut headers = HeaderMap::new();
        let method = if let Some(data) = body {
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            Method::Post(data.to_string())
        } else {
            Method::Get
        };
        let page = self.request(method, target, &headers)?;
        let data = json_body(&page)?;
        if data["waitTicket"].is_string() && self.link.host == Host::Factory {
            return Ok(data);
        }
        if data["code"] == "ERR_DL_001" {
            return Err(Error::Missing);
        }
        if self.link.host == Host::Filer {
            match data["status"].as_str() {
                Some("hour download limit reached") => {
                    return Err(Error::RateLimited(
                        number(&data["data"]["wait"]).unwrap_or(300),
                    ));
                }
                Some("user download slots filled" | "concurrent download limit reached") => {
                    return Err(Error::Slots);
                }
                Some("authentication required") => return Err(Error::Account),
                _ => {}
            }
        }
        if data["error"].is_string() || data["success"] == false {
            return Err(Error::Unavailable(
                number(&data["data"]["wait"]).unwrap_or(60),
            ));
        }
        Ok(data)
    }

    pub(super) fn fikper(&mut self, download: bool) -> Result<Option<Url>, Error> {
        let endpoint = "https://sapi.fikper.com/";
        let data = self.query(endpoint, Some(&json!({"fileHashName":self.link.id})))?;
        if number(&data["code"]) == Some(404) {
            return Err(Error::Missing);
        }
        let nested = data["message"]
            .as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok());
        let entry = nested.as_ref().unwrap_or(&data);
        let file = entry.get("data").unwrap_or(entry);
        self.info.name = file["name"].as_str().and_then(safe_component);
        self.info.size = number(&file["size"]);
        if file["password"] == true || entry["password"] == true {
            return Err(Error::Password);
        }
        if self.info.size.is_some_and(|s| s >= 2_147_483_648) {
            return Err(Error::Account);
        }
        if let Some(n) = number(&entry["remainingDelay"]).filter(|n| *n > 0) {
            return Err(Error::RateLimited(n));
        }
        if number(&data["code"]) == Some(405) {
            return Err(Error::Slots);
        }
        if self.info.name.is_none() && self.info.size.is_none() {
            return Err(Error::Invalid);
        }
        if !download {
            return Ok(None);
        }
        let body = json!({"captchaType":"recaptcha2","captchaValue":self.response()?,"fileHashName":self.link.id,"downloadToken":string(&entry["downloadToken"])?,"referrer":""});
        let result = self.query(endpoint, Some(&body))?;
        self.info.size = number(&result["size"]).or(self.info.size);
        Self::media(&result["directLink"])
    }

    pub(super) fn filer(&mut self, download: bool) -> Result<Option<Url>, Error> {
        let status = self.query(&format!("/api/status/{}.json", self.link.id), None)?;
        let file = &status["data"];
        if file["file_hash"] != self.link.id {
            return Err(Error::Missing);
        }
        self.info.name = safe_component(string(&file["file_name"])?);
        self.info.size = number(&file["file_size"]);
        if file["premium_only"] == true {
            return Err(Error::Premium);
        }
        if !download {
            return Ok(None);
        }
        let data = self.query(&format!("/api/file/{}", self.link.id), None)?;
        if data["premiumOnly"] == true {
            return Err(Error::Premium);
        }
        let query = form(&[("hCaptchaToken", self.response()?)]);
        let ticket = self.query(&format!("/api/file/request/{}?{query}", self.link.id), None)?;
        let wait = number(&ticket["wt"]).ok_or(Error::Invalid)?;
        if wait > 0 {
            self.wait(wait.saturating_add(10))?;
        }
        let result = self.query(
            "/api/file/download",
            Some(&json!({"ticket":string(&ticket["t"])?})),
        )?;
        Self::media(&result["downloadUrl"])
    }

    pub(super) fn disk(&mut self, download: bool) -> Result<Option<Url>, Error> {
        let (key, path) = self
            .link
            .id
            .rsplit_once(":/")
            .filter(|(key, _)| *key != "https" && *key != "http")
            .map_or_else(
                || (self.link.id.as_str(), String::from("/")),
                |(key, path)| (key, format!("/{path}")),
            );
        let query = form(&[("public_key", key), ("path", &path)]);
        let base = "https://cloud-api.yandex.com/v1/disk/public/resources";
        let file = self.query(&format!("{base}?{query}"), None)?;
        if file["type"] == "dir" {
            return Err(Error::Unsupported);
        }
        self.info.name = safe_component(string(&file["name"])?);
        self.info.size = number(&file["size"]);
        if !download {
            return Ok(None);
        }
        let data = self.query(&format!("{base}/download?{query}"), None)?;
        Self::media(&data["href"])
    }

    pub(super) fn nitro(&mut self, download: bool) -> Result<Option<Url>, Error> {
        let id = self.link.id.clone();
        let data = self.query(&format!("/api/v2/getFileInfo?files={id}"), None)?;
        let file = &data["result"]["files"][&id];
        if !file["status"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case("online"))
        {
            return Err(Error::Missing);
        }
        self.info.name = file["name"].as_str().and_then(safe_component);
        self.info.size = number(&file["size"]);
        if file["premiumOnly"] == true {
            return Err(Error::Premium);
        }
        if !download {
            return Ok(None);
        }
        let page = self.request(Method::Get, "", &HeaderMap::new())?;
        if !page.url.path().contains(&id) {
            return Err(Error::Missing);
        }
        let cookie = "/ajax/setCookie.php";
        self.ajax(Method::Post(format!("fileId={id}")), cookie)?;
        self.wait(5)?;
        let free = self.request(
            Method::Post("goToFreePage=".into()),
            page.url.as_str(),
            &HeaderMap::new(),
        )?;
        let mut bytes = [0_u8; 16];
        getrandom::fill(&mut bytes).map_err(|_| Error::Request)?;
        let hash = format!("{:032x}", u128::from_ne_bytes(bytes));
        self.web.seed_domain("nitroflare.com", "randHash", &hash);
        self.ajax(
            Method::Post(format!("randHash={hash}")),
            "/ajax/randHash.php",
        )?;
        self.ajax(Method::Post(format!("fileId={id}")), cookie)?;
        let endpoint = "/ajax/freeDownload.php";
        let timer = self.ajax(
            Method::Post(format!("method=startTimer&fileId={id}")),
            endpoint,
        )?;
        if timer.body.trim() != "1" {
            return Err(Error::Invalid);
        }
        let answer = self.response()?;
        let wait = first(rx!(r#"data-timer=["'](\d+)"#), &free.body)
            .map_or(Ok(60), str::parse)
            .map_err(|_| Error::Invalid)?;
        self.wait(wait)?;
        let field = if free.body.contains("h-captcha") {
            "h-captcha-response"
        } else {
            "captcha"
        };
        let post = form(&[
            ("method", "fetchDownload"),
            (field, answer),
            ("g-recaptcha-response", answer),
        ]);
        let reply = self.ajax(Method::Post(post), endpoint)?;
        let raw = reply.body.replace("\\/", "/");
        let url = first(rx!(r#"["'](https://[^"'<> ]+)"#), &raw).ok_or(Error::Invalid)?;
        Ok(Some(join(&reply.url, &decode(url))?))
    }

    pub(super) fn factory(&mut self, body: &str) -> Result<Option<Url>, Error> {
        let mut post = json!({"hash":self.link.id,"type":"free"});
        if let Some(token) = first(rx!(r#""requestToken"\s*:\s*"([^"]+)""#), body) {
            post["token"] = json!(token);
        }
        let endpoint = "/api/download/initiate";
        let mut data = self.query(endpoint, Some(&post))?;
        if let Some(ticket) = data["waitTicket"].as_str() {
            self.wait(number(&data["waitSeconds"]).ok_or(Error::Invalid)?)?;
            post["waitTicket"] = json!(ticket);
            data = self.query(endpoint, Some(&post))?;
        }
        if let Some(name) = data["filename"].as_str() {
            self.info.name = safe_component(name);
        }
        self.info.size = number(&data["fileSize"])
            .or_else(|| number(&data["filesize"]))
            .or(self.info.size);
        Self::media(data.get("url").unwrap_or_else(|| &data["downloadUrl"]))
    }
    pub(super) fn media(v: &Value) -> Result<Option<Url>, Error> {
        Ok(Some(Url::parse(string(v)?).map_err(|_| Error::Invalid)?))
    }
}

pub(super) fn restriction(s: &str) -> Option<Error> {
    if s.contains("DiskResourceDownloadLimitExceededError") {
        return Some(Error::Unavailable(3600));
    }
    if s.contains("DiskSymlinkTokenExpiredError") {
        return Some(Error::Unavailable(300));
    }
    if let Some(n) = first(
        rx!(r"(?:try again in|you have to wait|try in|versuchen Sie in)\s+(\d+)\s+min"),
        s,
    ) {
        return Some(Error::RateLimited(
            n.parse::<u64>().ok()?.saturating_mul(60),
        ));
    }
    if let Some(n) = first(
        rx!(r#"(?:limit_interval">|Try in |versuchen Sie in )(\d+)"#),
        s,
    ) {
        return Some(Error::RateLimited(n.parse().ok()?));
    }
    if rx!(r#"no_download_msg|html_download_api-not_exists|Datei wurde entfernt|assets/images/404\.png|error-not-found|Violated Site Terms of Use|member has deleted the upload|page you're looking for cannot be found|data-testid="dead-link|This file has been removed|File doesn't exist|file not found|file might be deleted|file link that you requested is not valid|this file was deleted|this file is no longer available because of a claim|DiskNotFoundError|"errorCode"\s*:\s*"?(?:251|252|300|325|FILE_NOT_FOUND)\b"#).is_match(s){return Some(Error::Missing)}
    if rx!(r#"(?:name|type)=["'](?:pass|password|file_password)["']|"requiresPassword"\s*:\s*true|password protected|enter a password to access|DiskResourcePassword"#).is_match(s){return Some(Error::Password)}
    if rx!(r#"premium (?:users |key )?only|you can download files up to|"requiresPremium"\s*:\s*true|"errorCode"\s*:\s*"?258\b"#).is_match(s){return Some(Error::Premium)}
    if rx!(r"file size limit|account required|0759nousr|you should log in to download|need to login at 4shared|return authenticate\(event|only available to subscribers|members only").is_match(s){return Some(Error::Account)}
    if rx!(
        r"cannot download more than one file in parallel|no free (?:download )?slots|alle slots|all downloading slots|can't download not more than"
    )
    .is_match(s)
    {
        return Some(Error::Slots);
    }
    if rx!(r"daily downloads limit").is_match(s) {
        return Some(Error::RateLimited(10800));
    }
    if rx!(r#"bandwidth limit|free downloading is not possible|used up your limit|download limit has been reached|DiskDownloadLimit|download time limit|"errorCode"\s*:\s*"?266\b"#).is_match(s){return Some(Error::RateLimited(1800))}
    if rx!(r#"temporary_unavailable|upgrading the site|overloading in the server|"errorCode"\s*:\s*"?257\b"#).is_match(s){return Some(Error::Unavailable(300))}
    None
}
