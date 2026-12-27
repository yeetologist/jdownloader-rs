use super::{
    Duration, Error, HeaderMap, HeaderValue, MAX_CHUNKS, Url, Visit, first, header, header_value,
    json, number, parse_json, rx, string, url_name, wait,
};

impl Visit<'_> {
    pub(super) fn copycase(&mut self) -> Result<Option<Url>, Error> {
        let fid = &self.link.fid;
        let path = match &self.link.folder {
            Some(f) => format!("file-folders/{f}/file/{fid}"),
            None => format!("files/{fid}"),
        };
        let api = format!("https://{}/api/v1/{path}", self.link.site);
        let resp = self.json(&api, None)?;
        let data = &resp["data"];
        if data["status"] == "deleted" {
            return Err(Error::NotFound);
        }
        if resp["captcha"] == true {
            return Err(Error::CaptchaRequired);
        }
        if resp["error"] == "password_required" {
            return Err(Error::Restricted);
        }
        self.metadata(&data["name"], &data["size"])?;
        if !self.download {
            return Ok(None);
        }
        let result = self.json(&format!("{api}/download"), Some(json!({"password":null})))?;
        let err = &result["error_info"];
        if result["captcha"] == true {
            return Err(Error::CaptchaRequired);
        }
        match err["id"].as_str() {
            Some("time") => Err(Error::RateLimited(
                number(&err["data"]["time"]).map(Duration::from_secs),
            )),
            Some("max_filesize_exceeded") => Err(Error::AccountRequired),
            Some(_) => Err(Error::Restricted),
            None => self.target(string(&result["redirect"])?),
        }
    }
    pub(super) fn mocha(&mut self) -> Result<Option<Url>, Error> {
        let token = self.link.folder.as_ref().unwrap_or(&self.link.fid);
        let api = format!("https://api.mocha.my/api/shares/{token}");
        let data = self.json(&api, None)?;
        let share = &data["share"];
        if share["isActive"] != true {
            return Err(Error::NotFound);
        }
        if share["passwordProtected"] == true && (self.download || self.link.folder.is_some()) {
            return Err(Error::Restricted);
        }
        if self.link.folder.is_some() {
            let list = self.json(&format!("{api}/folder"), None)?;
            let file = list["entries"]
                .as_array()
                .ok_or(Error::Protocol)?
                .iter()
                .find(|item| item["id"] == self.link.fid)
                .ok_or(Error::NotFound)?;
            self.metadata(&file["fileName"], &file["fileSize"])?;
        } else {
            self.metadata(&share["originalName"], &share["fileSize"])?;
        }
        self.blocked(Error::CaptchaRequired)
    }
    pub(super) fn matrix(&mut self) -> Result<Option<Url>, Error> {
        let data = self.json(
            "https://www.extmatrix.com/v2/api/files/check-links",
            Some(json!({"urls":self.link.url.as_str()})),
        )?;
        let item = data["items"]
            .as_array()
            .ok_or(Error::Protocol)?
            .iter()
            .find(|item| item["fileId"] == self.link.fid && item["status"] == "valid")
            .ok_or(Error::NotFound)?;
        self.metadata(&item["name"], &item["size"])?;
        if !self.download {
            return Ok(None);
        }
        let api = format!(
            "https://www.extmatrix.com/v2/api/download/{}",
            self.link.fid
        );
        let info = self.json(&api, None)?;
        if info["file"]["premiumOnly"] == true || info["viewer"]["loggedIn"] == false {
            return Err(Error::AccountRequired);
        }
        if info["file"]["unavailable"] == true {
            return Err(wait(1800));
        }
        let data = self.json(&format!("{api}/link"), Some(json!({})))?;
        match data["error"]["code"].as_str() {
            Some("file_unavailable") => Err(Error::NotFound),
            Some("premium_required" | "login_required") => Err(Error::AccountRequired),
            _ => self.target(string(&data["url"])?),
        }
    }
    pub(super) fn hat(&mut self) -> Result<Option<Url>, Error> {
        let data = self.json(
            "https://a.hatfile.com/JD2/api.php",
            Some(json!({"action":"fileinfo","url":self.link.url.as_str()})),
        )?;
        let file = &data["data"];
        match number(&data["status"]) {
            Some(0) if data["success"] == true => {}
            Some(101 | 102) => return Err(Error::NotFound),
            Some(1..=5) => return Err(Error::AccountRequired),
            Some(103 | 500) => return Err(wait(300)),
            Some(104) => return Err(wait(3600)),
            _ => return Err(Error::Protocol),
        }
        if file["online"] != true {
            return Err(Error::NotFound);
        }
        self.metadata(&file["filename"], &file["filesize"])?;
        self.info.resumable = file["resumable"].as_bool().unwrap_or(true);
        if let Some(n) = number(&file["maxchunks"])
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n > 0)
        {
            self.info.max_chunks = n.min(MAX_CHUNKS);
        }
        self.blocked(Error::AccountRequired)
    }
    pub(super) fn fex(&mut self) -> Result<Option<Url>, Error> {
        let auth = self.json("https://api.fex.net/api/v1/anonymous/upload-token", None)?;
        let token = string(&auth["token"])?;
        if token.contains(';') {
            return Err(Error::Protocol);
        }
        let mut h = HeaderMap::new();
        h.insert(
            header::AUTHORIZATION,
            header_value(&format!("Bearer {token}"))?,
        );
        h.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        self.cookies
            .set_domain("fex.net", "G_ENABLED_IDPS", "google");
        let folder = self.link.folder.clone().ok_or(Error::InvalidUrl)?;
        for page in 1..=100 {
            let url = format!(
                "https://api.fex.net/api/v2/file/share/children/{folder}?page={page}&sort_by=name&per_page=500&is_desc=1"
            );
            let (_, body) = self.request(
                Url::parse(&url).map_err(|_| Error::InvalidUrl)?,
                None,
                h.clone(),
            )?;
            let data = parse_json(&body)?;
            let files = data["children"].as_array().ok_or(Error::Protocol)?;
            if let Some(f) = files.iter().find(|f| {
                f["is_dir"] != true
                    && number(&f["id"]).is_some_and(|id| id.to_string() == self.link.fid)
            }) {
                self.metadata(&f["name"], &f["size"])?;
                self.cookies.set_domain("fex.net", "token", token);
                return self.target(string(&f["download_url"])?);
            }
            if page >= number(&data["pagination"]["pages"]).unwrap_or(1) {
                return Err(Error::NotFound);
            }
        }
        Err(Error::Protocol)
    }
    pub(super) fn otr(&mut self) -> Result<Option<Url>, Error> {
        let name = self.link.fid.clone();
        self.info.name = url_name(&name).ok_or(Error::Protocol)?;
        let form = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("api_version", "1")
            .append_pair("action", "validate")
            .append_pair("file", &name)
            .finish();
        let (_, body) = self.request(
            self.link
                .url
                .join("/api.php")
                .map_err(|_| Error::InvalidUrl)?,
            Some(form),
            HeaderMap::new(),
        )?;
        let data = parse_json(&body)?;
        let file = &data["file_ok"][&name];
        if file.is_null() {
            return Err(Error::NotFound);
        }
        self.info.size = number(&file["filesize"]);
        if !self.download {
            return Ok(None);
        }
        let (_, html) = self.page(self.link.url.clone())?;
        if let Some(src) = first(
            rx!(r#"<a\s+href="(https?://[^"]+)"[^>]*class="piwik_download download-button""#),
            &html,
        ) {
            return self.target(&src.replacen("http://", "https://", 1));
        }
        if let Some(c) =
            rx!(r"startCount\(\d+\s*,\s*\d+,\s*'([^']+)',\s*'([^']+)',\s*'([^']+)'").captures(&html)
        {
            return self.target(&format!("https://{}/{}/{}", &c[2], &c[1], &c[3]));
        }
        if let Some(id) = first(rx!(r"queueManager\.init\(\s*'([a-f0-9]+)'"), &html) {
            let data = self.json(&format!("/queue/api/status/{id}"), None)?;
            if data["status"] == "completed" {
                return self.target(string(&data["download_link"])?);
            }
            return Err(wait(20));
        }
        if html.contains("Warteschlange") || html.contains("Maximale Anzahl an Verbindungen") {
            return Err(wait(20));
        }
        Err(Error::Protocol)
    }
    pub(super) fn jamendo(&mut self) -> Result<Option<Url>, Error> {
        let url = Url::parse(&format!(
            "https://www.jamendo.com/api/tracks?id%5B%5D={}",
            self.link.fid
        ))
        .map_err(|_| Error::InvalidUrl)?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| Error::Io)?
            .as_millis();
        let digest = sha1_smol::Sha1::from(format!("{}{now}", url.path())).digest();
        let mut headers = HeaderMap::new();
        headers.insert("x-jam-call", header_value(&format!("${digest}*{now}~"))?);
        headers.insert("x-jam-version", HeaderValue::from_static("2udos4"));
        headers.insert(
            "x-requested-with",
            HeaderValue::from_static("XMLHttpRequest"),
        );
        for (k, v) in [
            ("jamAcceptCookie", "en"),
            ("jammusiclang", "en"),
            ("jamapplication", "true"),
        ] {
            self.cookies.set_domain("jamendo.com", k, v);
        }
        let (_, body) = self.request(url, None, headers)?;
        let tracks = parse_json(&body)?;
        let track = tracks
            .as_array()
            .ok_or(Error::Protocol)?
            .iter()
            .find(|t| number(&t["id"]).is_some_and(|id| id.to_string() == self.link.fid))
            .ok_or(Error::NotFound)?;
        if !track["status"]["nonAvailabilityReason"].is_null() {
            return Err(Error::NotFound);
        }
        self.info.name = format!("{}.mp3", string(&track["name"])?);
        match track["download"]["mp3"].as_str().filter(|s| !s.is_empty()) {
            Some(src) => self.target(src),
            None => self.blocked(Error::Restricted),
        }
    }
}
