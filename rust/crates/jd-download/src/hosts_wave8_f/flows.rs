use super::{
    Error, HeaderMap, HeaderValue, MAX_CHUNKS, Url, Value, Visit, first, header, hostweb, pages,
    parse_json, rx, size, string,
};
impl Visit<'_> {
    pub(super) fn btc(&mut self) -> Result<Option<Url>, Error> {
        let (_, s) = self.page(self.link.url.clone())?;
        if s.trim().eq_ignore_ascii_case("File Not Found") {
            return Err(Error::NotFound);
        }
        let original = first(
            rx!(r#"<font size=['"]3['"] color=['"]grey['"]>([^<]+)"#),
            &s,
        );
        if let Some(name) = original
            .or_else(|| first(rx!(r#"height: 45px;['"]>([^<]+)"#), &s))
            .or_else(|| first(rx!(r"<title>([^<]+)"), &s))
        {
            name.trim().clone_into(&mut self.info.name);
            if original.is_none() && s.contains("video/mp4") && !rx!(r"\.mp4$").is_match(name) {
                self.info.name.push_str(".mp4");
            }
        }
        self.info.size = first(rx!(r"Size:\s*<b>([^<]+)"), &s).and_then(|v| size(v, None));
        if !self.download {
            return Ok(None);
        }
        pages::errors(&s)?;
        let base =
            first(rx!(r#"use <a href=['"](https?://[^<>'"]+=)"#), &s).ok_or(Error::Protocol)?;
        let (_, r) = self.request(
            self.join("/commands/download.php")?,
            Some(format!("hash={}", self.link.fid)),
            HeaderMap::new(),
        )?;
        let token = hostweb::read_text(r)?;
        pages::errors(&token)?;
        if token.trim().is_empty() || token.contains('<') {
            return Err(Error::Protocol);
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
        self.target(&format!("{base}{}", token.trim()))
    }
    pub(super) fn hulk(&mut self) -> Result<Option<Url>, Error> {
        if self.link.fid.starts_with("playlistsong/") {
            return Err(Error::NotFound);
        }
        let (url, r) = self.request(
            self.join(&format!("https://www.hulkshare.com/{}", self.link.fid))?,
            None,
            HeaderMap::new(),
        )?;
        if url.path() == "/404.php" {
            return Err(Error::NotFound);
        }
        if let Some(name) = r
            .headers()
            .get(header::CONTENT_DISPOSITION)
            .and_then(|v| first(rx!(r#"filename="?([^";]+)"#), v.to_str().ok()?))
        {
            self.info.name = name.to_owned();
            self.info.size = r
                .headers()
                .get(header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok()?.parse().ok());
            return Ok(Some(url));
        }
        let s = hostweb::read_text(r)?;
        pages::errors(&s)?;
        let alt = rx!(
            r#"(?:jp-file-string">|Filename:</b></td><td >|<title>Listen to )([^<]+?)(?: on Hulkshare|</)"#
        );
        let title = first(rx!(r#"(?:fileName\s*=\s*|fname" value=)"([^"]+)"#), &s)
            .or_else(|| first(alt, &s))
            .or_else(|| first(rx!(r#"og:title" content="([^"]+)"#), &s))
            .or_else(|| first(rx!(r"(?:<title>|<h2>)(.*?)(?: - Hulk Share|</h2>)"), &s))
            .ok_or(Error::NotFound)?;
        title.clone_into(&mut self.info.name);
        if s.contains("socialplayer/hsfbPlayer") && !self.info.name.contains('.') {
            self.info.name.push_str(".mp3");
        }
        self.info.size = first(
            rx!(r#"(?:<small>\(|Size:</b> |tsSize">|\()([0-9.,]+\s*(?:bytes|[kmgt]?b))"#),
            &s,
        )
        .and_then(|v| size(v, None));
        if !self.download {
            return Ok(None);
        }
        let mut api = self.join("https://www.hulkshare.com/api.php")?;
        let q = serde_json::json!({"header":{"clientRevision":1.3,"system":"windows 7","userId":""},"function":"file","parameters":{"fileCode":[self.link.fid]}});
        api.query_pairs_mut().append_pair("q", &q.to_string());
        let mut popup = self.join("https://www.hulkshare.com/static.php?op=adv_video_popup")?;
        popup.query_pairs_mut().append_pair(
            "h",
            &format!(
                "https://www.hulkshare.com/dl/{}/hulkshare.mp3?d=1",
                self.link.fid
            ),
        );
        for u in [api, popup] {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            let r = self
                .api
                .get(&u, &HeaderMap::new(), self.cookies.header_for(&u))
                .map_err(|_| Error::Network)?;
            self.cookies.absorb(&u, r.headers());
            super::status(self.info.site, &r)?;
            if let Some(next) = hostweb::redirect(r.status(), r.headers(), &u) {
                return self.target(next?.as_str());
            }
            pages::errors(&hostweb::read_text(r)?)?;
        }
        self.hulk_form(s)
    }
    fn hulk_form(&mut self, mut html: String) -> Result<Option<Url>, Error> {
        if html.contains("\"download1\"") {
            let mut form =
                Url::parse("https://www.hulkshare.com").map_err(|_| Error::InvalidUrl)?;
            form.query_pairs_mut()
                .append_pair("op", "download1")
                .append_pair("usr_login", "")
                .append_pair("id", &self.link.fid)
                .append_pair("fname", &self.info.name)
                .append_pair("referer", "")
                .append_pair("method_free", "Free Download");
            let (_, r) = self.request(
                self.join(&format!("https://www.hulkshare.com/{}", self.link.fid))?,
                form.query().map(str::to_owned),
                HeaderMap::new(),
            )?;
            html = hostweb::read_text(r)?;
            pages::errors(&html)?;
        }
        let direct = rx!(
            r#"(?:This direct link will be available for your IP.*?|Download: <a )href="([^"]+)""#
        );
        let path = rx!(r#""((?:https?://[\w.]+)?/(?:d|hulkdl|dl)/[a-z0-9]+/[^"]+)""#);
        if let Some(src) = first(direct, &html).or_else(|| first(path, &html)) {
            return self.target(src);
        }
        if html.contains("padding-left:") {
            return Err(Error::CaptchaRequired);
        }
        if html.contains("password") {
            return Err(Error::Restricted);
        }
        Err(Error::Unsupported)
    }
    pub(super) fn disc(&mut self) -> Result<Option<Url>, Error> {
        let mut headers = self.xhr()?;
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        let id = self.link.fid.clone();
        let embed = if self.link.url.path().starts_with("/embed/") {
            self.disc_html()?
        } else {
            let path = format!("/file/file_data/get{}/{}", self.link.url.path(), id);
            let (_, r) = self
                .request(self.join(&path)?, None, headers.clone())
                .map_err(|e| {
                    if e == Error::NotFound {
                        Error::Restricted
                    } else {
                        e
                    }
                })?;
            let body = hostweb::read_text(r)?;
            pages::errors(&body)?;
            if let Ok(root) = parse_json(&body) {
                let data = &root["response"]["data"];
                if data["file_exists"] == false || data["file_abused"] == true {
                    return Err(Error::NotFound);
                }
                let f = &data["file_data"];
                if number(&f["inTrash"]) == Some(1) && data["is_my_file"] != true {
                    return Err(Error::AccountRequired);
                }
                string(&f["fileName"])?.clone_into(&mut self.info.name);
                if let Ok(ext) = string(&f["fileExtension"]) {
                    self.info.name.push('.');
                    self.info.name.push_str(ext);
                }
                self.info.size = number(&f["fileSize"]);
                data["file_interface_data"]["content_link"]
                    .as_str()
                    .filter(|s| s.contains("/embed/"))
                    .map(str::to_owned)
            } else {
                self.disc_html()?
            }
        };
        if !self.download {
            return Ok(None);
        }
        let body = serde_json::json!({"item_id":id,"item_type":1,"code":"","file_id":id.parse::<u64>().map_err(|_|Error::InvalidUrl)?,"no_headers":1,"menu_visible":0});
        let (_, r) = self.request(
            self.join("/download/payment_info")?,
            Some(body.to_string()),
            headers,
        )?;
        let body = hostweb::read_text(r)?;
        let root = parse_json(&body)?;
        let data = &root["response"]["download_data"];
        if let Ok(base) = string(&data["download_url"]) {
            let item = number(&data["item_id"]).ok_or(Error::Protocol)?;
            let time = number(&data["time"]).ok_or(Error::Protocol)?;
            return self.target(&format!("{base}{item}/{time}"));
        }
        let Some(embed) = embed else {
            pages::errors(&body)?;
            return Err(Error::Protocol);
        };
        let (_, s) = self.page(self.join(&embed)?)?;
        pages::errors(&s)?;
        let src = first(rx!(r#"data-video-url="([^"]+)"#), &s)
            .or_else(|| {
                first(
                    rx!(r#"(https?://stream\.[^/]+/(?:audio|video)/\d+/[^/"]+)"#),
                    &s,
                )
            })
            .ok_or(Error::Protocol)?;
        self.info.size = None;
        self.info.max_chunks = MAX_CHUNKS;
        self.target(src)
    }
    fn disc_html(&mut self) -> Result<Option<String>, Error> {
        let (_, mut s) = self.page(self.link.url.clone())?;
        pages::errors(&s)?;
        if self.link.url.path().starts_with("/embed/") {
            let file = rx!(r#"(https?://[^/"']+/[^,"']+,f-\d+,[^/"']+)"#)
                .find_iter(&s)
                .find(|u| super::link_id(u.as_str()).ok().as_ref() == Some(&self.info.id))
                .ok_or(Error::NotFound)?;
            s = self.page(self.join(file.as_str())?)?.1;
            pages::errors(&s)?;
        }
        first(rx!(r#"itemprop="name"[^>]*>\s*([^<{]+)"#), &s)
            .ok_or(Error::Protocol)?
            .clone_into(&mut self.info.name);
        self.info.size = first(rx!(r#"(?:frameFilesCountNumber|value)['"]>([^<]+)"#), &s)
            .and_then(|v| size(v, None));
        Ok(["audio", "video"]
            .into_iter()
            .map(|kind| format!("/embed/{kind}/{}", self.link.fid))
            .find(|path| s.contains(path)))
    }
}
fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}
