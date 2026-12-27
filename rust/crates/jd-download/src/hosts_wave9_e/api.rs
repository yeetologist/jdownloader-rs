use super::{
    Error, HeaderMap, Url, Value, Visit, first, header, header_value, pages::extension, rx,
};
use chrono::{DateTime, Local, Utc};

fn url(raw: &str) -> Result<Url, Error> {
    Url::parse(raw).map_err(|_| Error::Protocol)
}
fn json(s: &str) -> Result<Value, Error> {
    serde_json::from_str(s).map_err(|_| Error::Protocol)
}
fn field(v: &Value) -> Result<&str, Error> {
    v.as_str().filter(|s| !s.is_empty()).ok_or(Error::Protocol)
}
fn segment(v: &Value) -> Result<&str, Error> {
    let s = field(v)?;
    if rx!(r"^[a-z0-9_-]+$").is_match(s) {
        Ok(s)
    } else {
        Err(Error::Protocol)
    }
}
impl Visit<'_> {
    pub(super) fn clip(&mut self, id: &str) -> Result<Option<Url>, Error> {
        let mut h = HeaderMap::new();
        h.insert(header::CONTENT_TYPE, header_value("application/json")?);
        h.insert("x-team", header_value("video-services")?);
        h.insert(header::ORIGIN, header_value("https://app.pluralsight.com")?);
        for quality in ["1280x720", "1024x768"] {
            let body = serde_json::json!({"boundedContext":"course","clipId":id,"mediaType":"mp4","quality":quality,"online":true,"versionId":""});
            let s = self.request(
                url("https://app.pluralsight.com/video/clips/v3/viewclip")?,
                h.clone(),
                Some(body.to_string()),
            )?;
            if s.contains("mp4 encoding not found") {
                continue;
            }
            let v = json(&s)?;
            let src = v["urls"]
                .as_array()
                .and_then(|a| {
                    a.iter()
                        .filter_map(|e| e["url"].as_str())
                        .find(|s| !s.is_empty() && !s.to_ascii_lowercase().contains("expiretime="))
                })
                .ok_or(Error::AccountRequired)?;
            self.info.name = format!("{id}.mp4");
            return self.target(src);
        }
        Err(Error::NotFound)
    }
    pub(super) fn redgifs(&mut self, id: &str) -> Result<Option<Url>, Error> {
        let mut h = HeaderMap::new();
        h.insert(header::ORIGIN, header_value("https://www.redgifs.com")?);
        h.insert(header::REFERER, header_value("https://www.redgifs.com/")?);
        let auth = json(&self.request(
            url("https://api.redgifs.com/v2/auth/temporary")?,
            h.clone(),
            None,
        )?)?;
        h.insert(
            header::AUTHORIZATION,
            header_value(&format!("Bearer {}", field(&auth["token"])?))?,
        );
        let v = json(&self.request(
            url(&format!(
                "https://api.redgifs.com/v2/gifs/{id}?views=yes&users=yes&niches=yes"
            ))?,
            h,
            None,
        )?)?;
        let gif = &v["gif"];
        let fid = field(&gif["id"])?;
        let urls = &gif["urls"];
        let src = field(&urls["hd"]).or_else(|_| field(&urls["sd"]))?;
        let date = gif["createDate"]
            .as_i64()
            .and_then(|t| DateTime::from_timestamp(t, 0))
            .map(|d| d.with_timezone(&Local).format("%Y-%m-%d_").to_string())
            .unwrap_or_default();
        let user = gif["userName"]
            .as_str()
            .filter(|s| !s.is_empty() && *s != fid)
            .map(|s| format!("{s} - "))
            .unwrap_or_default();
        self.info.name = format!("{date}{user}{fid}.{}", extension(src, "mp4"));
        self.target(src)
    }
    pub(super) fn ronemo(&mut self, id: &str) -> Result<Option<Url>, Error> {
        let v = json(&self.page(url(&format!(
            "https://ronemo.com/api/video/load-video-info?idVideo={id}"
        ))?)?)?;
        if v["success"] == 0 {
            return Err(Error::NotFound);
        }
        let title = v["data"]["name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(id);
        self.info.name = format!("{}.mp4", title.trim());
        self.info.resumable = false;
        self.info.max_chunks = 1;
        if self.download {
            field(&v["link"])?;
            Err(Error::Unsupported)
        } else {
            Ok(None)
        }
    }
    pub(super) fn swiss(&mut self, id: &str) -> Result<Option<Url>, Error> {
        if self.link.url.path().starts_with("/dl/") {
            return self.inertia(id);
        }
        let v = json(&self.page(url(&format!(
            "https://www.swisstransfer.com/api/links/{id}"
        ))?)?)?;
        let data = &v["data"];
        match data["type"].as_str() {
            Some("expired") => return Err(Error::NotFound),
            Some("need_password" | "wrong_password") => return Err(Error::Restricted),
            _ => {}
        }
        if !data["deletedDate"].is_null()
            || data["expiredDate"]
                .as_str()
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .is_some_and(|d| d < Utc::now())
        {
            return Err(Error::NotFound);
        }
        if data["downloadCounterCredit"]
            .as_i64()
            .is_some_and(|n| n <= 0)
        {
            return Err(Error::NotFound);
        }
        let container = &data["container"];
        let files = container["files"].as_array().ok_or(Error::Protocol)?;
        let host = field(&data["downloadHost"])?;
        if !rx!(r"^[a-z0-9.-]+$").is_match(host) {
            return Err(Error::InvalidUrl);
        }
        let mut src = format!("https://{host}/api/download/{id}");
        match files.as_slice() {
            [] => return Err(Error::NotFound),
            [f] => {
                field(&f["fileName"])?.clone_into(&mut self.info.name);
                self.info.size = f["fileSizeInBytes"]
                    .as_u64()
                    .or_else(|| f["receivedSizeInBytes"].as_u64());
                src.push('/');
                src.push_str(segment(&f["UUID"])?);
            }
            _ => {
                self.info.name = format!("swisstransfer_{}.zip", segment(&data["containerUUID"])?);
                self.info.size = container["sizeUploaded"].as_u64();
                self.info.resumable = false;
                self.info.max_chunks = 1;
            }
        }
        self.target(&src)
    }
    fn inertia(&mut self, id: &str) -> Result<Option<Url>, Error> {
        let h = self.page(url(&format!("https://www.swisstransfer.com/dl/{id}"))?)?;
        let v =
            json(first(rx!(r#"data-page="app"[^>]*>(.*?)</script>"#), &h).ok_or(Error::Protocol)?)?;
        if v["component"]
            .as_str()
            .is_some_and(|s| s.starts_with("errors/"))
        {
            return Err(Error::NotFound);
        }
        let t = &v["props"]["transfer"];
        if t.is_null() {
            return Err(Error::Restricted);
        }
        if t["expires_at"]
            .as_i64()
            .is_some_and(|n| n > 0 && n < Utc::now().timestamp())
        {
            return Err(Error::NotFound);
        }
        let file = match t["files"].as_array().ok_or(Error::Protocol)?.as_slice() {
            [] => return Err(Error::NotFound),
            [f] => f,
            _ => return Err(Error::Unsupported),
        };
        field(&file["path"])?
            .rsplit('/')
            .next()
            .ok_or(Error::Protocol)?
            .clone_into(&mut self.info.name);
        self.info.size = file["size"].as_u64();
        if !self.download {
            return Ok(None);
        }
        let fid = segment(&file["id"])?;
        let endpoint = url(&format!(
            "https://www.swisstransfer.com/api/1/links/{id}/files/{fid}"
        ))?;
        let mut headers = HeaderMap::new();
        headers.insert(header::ACCEPT, header_value("application/json")?);
        let result = json(&self.request(endpoint, headers, None)?)?;
        if result["message"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case("Download Number Exceeded"))
        {
            return Err(Error::NotFound);
        }
        if result["result"] != "success" {
            return Err(Error::Restricted);
        }
        self.target(field(&result["data"]["url"])?)
    }
    pub(super) fn srf(&mut self, id: &str) -> Result<Option<Url>, Error> {
        let page;
        let urn = if id.starts_with("urn:") {
            id
        } else {
            page = self.page(self.link.url.clone())?;
            first(
                rx!(r#"(?:data-assetid="|"urn"\s*:\s*")(urn:[a-z]+:(?:video|audio):[a-z0-9-]+)"#),
                &page,
            )
            .ok_or(Error::NotFound)?
        };
        let v=json(&self.page(url(&format!("https://il.srgssr.ch/integrationlayer/2.0/mediaComposition/byUrn/{urn}.json?onlyChapters=false&vector=portalplay"))?)?)?;
        let list = v["chapterList"].as_array().ok_or(Error::Protocol)?;
        let item = list
            .iter()
            .find(|c| c["urn"] == urn)
            .or_else(|| list.first())
            .ok_or(Error::NotFound)?;
        if !item["blockReason"].is_null() {
            return Err(Error::Restricted);
        }
        let date = field(&item["date"])?.get(..10).ok_or(Error::Protocol)?;
        let base = format!(
            "{date}_{}_{}",
            field(&item["vendor"])?,
            field(&item["title"])?
        );
        for (quality, key, height) in [("HD", "podcastHdUrl", 720), ("SD", "podcastSdUrl", 360)] {
            let src = field(&item[key]).ok().or_else(|| {
                item["resourceList"].as_array()?.iter().find(|r| {
                    r["quality"] == quality
                        && matches!(r["protocol"].as_str(), Some("HTTP" | "HTTPS"))
                })?["url"]
                    .as_str()
            });
            if let Some(s) = src {
                self.info.name = if item["mediaType"] == "AUDIO" {
                    format!("{base}.mp3")
                } else {
                    format!("{base}_{height}.mp4")
                };
                return self.target(s);
            }
        }
        Err(Error::Unsupported)
    }
}
impl Visit<'_> {
    pub(super) fn trailer(&mut self, id: &str) -> Result<Option<Url>, Error> {
        let login = self.link.url.join("/login").map_err(|_| Error::Protocol)?;
        let page = self.page(login.clone())?;
        let instance =
            first(rx!(r#""jwt"\s*:\s*"([^"]+)""#), &page).ok_or(Error::AccountRequired)?;
        let mut headers = HeaderMap::new();
        headers.insert("instance", header_value(instance)?);
        headers.insert(
            header::ORIGIN,
            header_value(&login.origin().ascii_serialization())?,
        );
        headers.insert(header::REFERER, header_value(login.as_str())?);
        let endpoint = url(&format!(
            "https://site-api.project1service.com/v2/releases/{id}"
        ))?;
        let data = json(&self.request(endpoint, headers, None)?)?;
        let result = &data["result"];
        let files = &result["videos"]["mediabook"]["files"];
        let items: Vec<_> = match files {
            Value::Array(a) => a.iter().collect(),
            Value::Object(m) => m.values().collect(),
            _ => return Err(Error::AccountRequired),
        };
        let (_, file, src) = items
            .into_iter()
            .filter_map(|f| {
                if f["codec"] == "av1" {
                    return None;
                }
                let height = f["format"]
                    .as_str()?
                    .strip_suffix('p')?
                    .parse::<u32>()
                    .ok()?;
                let src = field(&f["urls"]["download"])
                    .or_else(|_| field(&f["urls"]["view"]))
                    .ok()?;
                Some((height, f, src))
            })
            .max_by_key(|(height, _, _)| *height)
            .ok_or(Error::Unsupported)?;
        let title = result["title"].as_str().unwrap_or(id);
        self.info.name = url(src)?
            .query_pairs()
            .find(|(k, _)| k == "filename")
            .map_or_else(
                || format!("{title}_progressive.mp4"),
                |(_, v)| v.into_owned(),
            );
        self.info.size = file["sizeBytes"].as_u64().filter(|n| *n > 0);
        self.target(src)
    }
}
