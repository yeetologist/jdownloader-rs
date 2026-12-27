use super::{
    Error, HeaderMap, HeaderValue, Url, Visit, first, header, header_value, json, parse_json, rx,
    string, wait,
};
use std::time::Duration;

impl Visit<'_> {
    pub(super) fn tvigle(&mut self) -> Result<Option<Url>, Error> {
        let id = if self.link.url.host_str() == Some("cloud.tvigle.ru") {
            self.link.fid.clone()
        } else {
            let (url, page) = self.page(self.link.url.clone())?;
            let patterns = [
                rx!(r#"cloudId\s*=\s*['"](\d+)"#),
                rx!(r#"video-preview current_playing" id="(\d+)"#),
                rx!(r"api/v1/video/(\d+)"),
                rx!(r"cloud\.tvigle\.ru/video/(\d+)"),
                rx!(r#""first_video_id":\s*(\d+)"#),
            ];
            patterns
                .iter()
                .find_map(|re| first(re, &page))
                .ok_or_else(|| {
                    if page.contains(url.path()) {
                        Error::Protocol
                    } else {
                        Error::NotFound
                    }
                })?
                .to_owned()
        };
        let (_, raw) = self.page(self.join("/api/bff/updateAppToken")?)?;
        let token = parse_json(&raw)?;
        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            header_value(&format!("Token {}", string(&token["token"])?))?,
        );
        let (_, raw) = self.request(self.join(&format!("/api/video/{id}/"))?, None, headers)?;
        let meta = parse_json(&raw).map_err(|_| Error::NotFound)?;
        self.info.name = super::video::mp4(string(&meta["name"]).unwrap_or(&id));
        if !self.download {
            return Ok(None);
        }
        let content = &meta["content_id"];
        let key = content
            .as_str()
            .map(str::to_owned)
            .or_else(|| content.as_u64().map(|n| n.to_string()))
            .ok_or(Error::Protocol)?;
        if !rx!(r"^[a-z0-9_-]+$").is_match(&key) {
            return Err(Error::Protocol);
        }
        let (_, raw) =
            self.page(self.join(&format!("https://cloud.tvigle.ru/api/play/video/{key}/"))?)?;
        let playlist = parse_json(&raw)?;
        let v = &playlist["playlist"]["items"][0];
        if v["isGeoBlocked"] == true {
            return Err(Error::Restricted);
        }
        if !v["errorType"].is_null() {
            return Err(match v["errorType"].as_u64() {
                Some(1 | 7) => Error::NotFound,
                _ => Error::Protocol,
            });
        }
        for q in ["1080p", "720p", "480p", "360p", "240p", "180p"] {
            if let Ok(src) = string(&v["videos"]["mp4"][q]) {
                self.info.size = v["video_files_size"]["mp4"][q].as_u64();
                return self.target(src);
            }
        }
        Err(if v["videos"].is_object() {
            Error::Unsupported
        } else {
            Error::Protocol
        })
    }

    pub(super) fn issuu(&mut self) -> Result<Option<Url>, Error> {
        let mut api = self.join("/oembed?format=json")?;
        api.query_pairs_mut()
            .append_pair("url", self.link.url.as_str());
        let (_, raw) = self.page(api)?;
        let meta = parse_json(&raw)?;
        self.info.name = format!("{}.pdf", string(&meta["title"])?);
        if !self.download {
            return Ok(None);
        }
        if !meta["thumbnail_url"]
            .as_str()
            .is_some_and(|v| rx!(r"^https?://image\.issuu\.com/[^/]+/").is_match(v))
        {
            let (_, s) = self.page(self.link.url.clone())?;
            if !rx!(r#""documentId"\s*:\s*"?[a-z0-9_-]+"#).is_match(&s) {
                return Err(Error::Restricted);
            }
        }
        let user = self
            .link
            .url
            .path()
            .split('/')
            .nth(1)
            .ok_or(Error::Protocol)?;
        let (_, raw) = self.page(self.join(&format!(
            "/call/document-page/document-download/{user}/{}",
            self.link.fid
        ))?)?;
        let data = parse_json(&raw)?;
        if data["code"] == 15 || data["message"] == "Download limit reached" {
            return Err(wait(300));
        }
        if data["message"] == "Document access denied" {
            return Err(Error::Restricted);
        }
        let target = self.target(string(&data["url"])?)?;
        for _ in 0..30 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            self.api.pause(Duration::from_millis(100));
        }
        Ok(target)
    }

    pub(super) fn kshared(&mut self) -> Result<Option<Url>, Error> {
        let (_, page) = self.page(self.link.url.clone())?;
        let hash = first(
            rx!(r#"(?:\bhash\s*:|window\.___ha\s*=)\s*["']([^"']+)"#),
            &page,
        )
        .ok_or(Error::Protocol)?;
        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            header_value(&format!("Bearer {hash}"))?,
        );
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        headers.insert(header::REFERER, header_value(self.link.url.as_str())?);
        let body = json!({"fileid":self.link.fid}).to_string();
        let (_, raw) = self.request(
            self.join("https://www.kshared.com/v1/drive/get_download")?,
            Some(body),
            headers,
        )?;
        let data = parse_json(&raw.replace("}{", ",")).map_err(|_| Error::NotFound)?;
        if data["error"] == true {
            return Err(
                match string(&data["reason"])?.to_ascii_lowercase().as_str() {
                    "notfound" => Error::NotFound,
                    "invalidpassword" | "accountnotfound" => Error::AccountRequired,
                    "bandwidth" => wait(300),
                    _ => Error::RateLimited(None),
                },
            );
        }
        let file = &data["file"];
        if file.is_null() {
            return Err(Error::NotFound);
        }
        string(&file["name"])?.clone_into(&mut self.info.name);
        self.info.size = file["size"].as_u64();
        if !self.download {
            return Ok(None);
        }
        if file["locked"]
            .as_str()
            .is_some_and(|v| v.eq_ignore_ascii_case("premium"))
        {
            return Err(Error::AccountRequired);
        }
        if file["hasPassword"] == true {
            return Err(Error::Restricted);
        }
        Err(Error::CaptchaRequired)
    }

    pub(super) fn firefile(&mut self) -> Result<Option<Url>, Error> {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-requested-with",
            HeaderValue::from_static("XMLHttpRequest"),
        );
        let url = self.join(&format!(
            "/secure/drive/shareable-links/{}?&withEntries=true",
            self.link.fid
        ))?;
        let (_, raw) = self.request(url, None, headers)?;
        let data = parse_json(&raw).map_err(|_| Error::NotFound)?;
        let entry = &data["link"]["entry"];
        if entry.is_null() {
            return Err(Error::NotFound);
        }
        string(&entry["name"])?;
        self.info.size = Some(
            entry["file_size"]
                .as_u64()
                .or_else(|| entry["file_size"].as_str()?.parse().ok())
                .ok_or(Error::Protocol)?,
        );
        if self.download {
            return Err(Error::Unsupported);
        }
        Ok(None)
    }
}
