use super::{Error, HeaderValue, Url, Value, Visit, first, header, parse_json, rx, size, string};
use std::fmt::Write;

impl Visit<'_> {
    fn json(&mut self, path: &str) -> Result<Value, Error> {
        let (_, s) = self.page(self.join(path)?)?;
        parse_json(&s)
    }
    pub(super) fn anon(&mut self) -> Result<Option<Url>, Error> {
        let id = self.link.fid.clone();
        let mut media = self.join(&format!("/download/{id}"))?;
        media.set_query(self.link.url.query());
        self.referer.set_query(None);
        match self.json(&format!("/api/files/{id}")) {
            Err(Error::Restricted) if media.query().is_some() || !self.download => {}
            Err(e) => return Err(e),
            Ok(v) => {
                if v["deleted"] == true || v["banned"] == true || v["msg"] == "File not found" {
                    return Err(Error::NotFound);
                }
                if !v["msg"].is_null() {
                    return Err(Error::Restricted);
                }
                string(&v["filename"])?.clone_into(&mut self.info.name);
                self.info.size = Some(v["size"].as_u64().ok_or(Error::Protocol)?);
            }
        }
        Ok(Some(media))
    }
    pub(super) fn epub(&mut self) -> Result<Option<Url>, Error> {
        let (url, s) = self.page(self.link.url.clone())?;
        self.referer = url;
        let title = first(rx!(r"^/(?:book|books)/[0-9]+-([^/]+)"), self.referer.path())
            .or_else(|| first(rx!(r"<title>([^<]+)"), &s))
            .unwrap_or(&self.link.fid);
        let entry = rx!(r"<li\b[^>]*>.*?</li>")
            .find_iter(&s)
            .map(|m| m.as_str())
            .find(|v| first(rx!(r"/downloads/([0-9]+)"), v) == Some(&self.link.fid))
            .unwrap_or(&s);
        let ext = if rx!(r"Kindle").is_match(entry) {
            "mobi"
        } else {
            "epub"
        };
        self.info.name = format!("{title}.{ext}");
        self.info.size =
            first(rx!(r"([0-9.,]+\s*(?:KB|MB|GB))"), entry).and_then(|v| size(v, None));
        if !self.download {
            return Ok(None);
        }
        let mut h = self.xhr()?;
        h.insert(header::REFERER, super::header_value(self.referer.as_str())?);
        h.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        let endpoint = self.join("https://www.epubbooks.com/downloads")?;
        let (_, response) =
            self.request(endpoint, Some(format!(r#"{{"id": {}}}"#, self.link.fid)), h)?;
        let v = parse_json(&response)?;
        let id = match &v["id"] {
            Value::Number(n) => n.to_string(),
            Value::String(s) if rx!(r"^[a-z0-9_-]+$").is_match(s) => s.clone(),
            _ => return Err(Error::Protocol),
        };
        self.target(&format!("https://www.epubbooks.com/downloads/{id}/file"))
    }
    pub(super) fn france(&mut self) -> Result<Option<Url>, Error> {
        let (id, cat) = self.link.fid.split_once('@').ok_or(Error::InvalidUrl)?;
        let cat = if cat == "null" { "" } else { cat };
        let api = self.join(&format!(
        "https://k7.ftven.fr/videos/{id}?country_code=FR&catalogue={cat}&device_type=desktop&browser=chrome"
    ))?;
        let (url, s) = self.page(api)?;
        self.referer = url;
        let v = parse_json(&s)?;
        let meta = &v["meta"];
        let npaw = &v["markers"]["npaw"];
        let video = &v["video"];
        if video["drm"] == true {
            return Err(Error::Restricted);
        }
        if video["format"] != "mp4-dp" {
            return Err(Error::Unsupported);
        }
        let channel = string(&npaw["channel"]).unwrap_or("francetelevisions");
        let title = string(&meta["title"]).or_else(|_| string(&npaw["title"]))?;
        let mut name = String::new();
        if let Ok(d) = string(&meta["broadcasted_at"]) {
            name.push_str(d.split('T').next().unwrap_or(d));
            name.push('_');
        }
        write!(name, "{channel}_{title}").map_err(|_| Error::Io)?;
        if let Ok(e) = string(&v["markers"]["estat"]["newLevel4"]) {
            name.push('_');
            name.push_str(e);
        }
        if let Ok(t) = string(&meta["additional_title"]).or_else(|_| string(&npaw["title_episode"]))
        {
            name.push_str(" - ");
            name.push_str(t);
        }
        self.info.name = format!("{name}.mp4");
        self.target(string(&video["url"])?)
    }
    pub(super) fn rutube(&mut self) -> Result<Option<Url>, Error> {
        let mut api = self.join(&format!("/api/play/options/{}/", self.link.fid))?;
        api.query_pairs_mut()
            .append_pair("no_404", "true")
            .append_pair("referer", self.link.url.as_str())
            .extend_pairs([
                ("pver", "v2"),
                ("client", "wdp"),
                ("mq", "all"),
                ("av1", "1"),
                ("ac_client", "web"),
                ("ver", "2.117.0"),
                ("ad_ver", "v2"),
                ("cvid", ""),
                ("ac_request_id", ""),
            ])
            .extend_pairs(self.link.url.query_pairs());
        let v = parse_json(&self.page(api)?.1)?;
        if v["has_video"] == false {
            return Err(Error::NotFound);
        }
        if v["detail"]["type"] == "blocking_rule" {
            return Err(Error::Restricted);
        }
        if !v["detail"].is_null() && v["effective_video"].is_null() {
            return Err(Error::NotFound);
        }
        let b = &v["video_balancer"];
        let src = b["mp4"]
            .as_str()
            .or_else(|| {
                b["default"]
                    .as_str()
                    .filter(|s| rx!(r"\.mp4(?:\?|$)").is_match(s))
            })
            .ok_or(Error::Unsupported)?;
        let title = string(&v["title"])?;
        let suffix = v["height"]
            .as_u64()
            .map(|h| format!("_{h}p"))
            .unwrap_or_default();
        self.info.name = format!("{title}{suffix}.mp4");
        self.target(src)
    }
    pub(super) fn story(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let author = rx!(r#"/c/[^"]+"[^>]*>\s*([^<>"]+)\s*</a>.*?>\s*([^<>"]+)\s*</(?:div|span)>"#)
            .captures(s);
        self.info.name = if let Some(c) = author {
            format!("{} - {}.html", c[1].trim(), c[2].trim())
        } else {
            format!("{}.html", self.link.fid)
        };
        if !self.download {
            return Ok(None);
        }
        let id = first(
            rx!(r#""?favorite_count"?\s*:\s*[0-9]+\s*,\s*"?id"?\s*:\s*([0-9]+)"#),
            s,
        )
        .ok_or(Error::Protocol)?;
        let mut data = String::new();
        let mut pages = 1;
        for n in 1..=1000 {
            let path = format!(
                "https://literotica.com/api/3/stories/{id}?params=%7B%22contentPage%22%3A{n}%7D"
            );
            let v = self.json(&path).map_err(|e| {
                if n > 1 && e == Error::NotFound {
                    Error::RateLimited(None)
                } else {
                    e
                }
            })?;
            if n == 1 {
                pages = v["meta"]["pages_count"].as_u64().unwrap_or(1);
            }
            write!(data, "<br  />***** Page {n} *****<br  />").map_err(|_| Error::Io)?;
            data.push_str(&string(&v["pageText"])?.replace("\r\n", "<br  />"));
            if data.len() > 32 << 20 {
                return Err(Error::Unsupported);
            }
            if n >= pages {
                self.info.size = Some(data.len() as u64);
                self.story = Some(data.into_bytes().into());
                return Ok(None);
            }
        }
        Err(Error::Unsupported)
    }
    pub(super) fn zoom(&mut self) -> Result<Option<Url>, Error> {
        let (url, mut s) = self.page(self.link.url.clone())?;
        self.referer = url;
        let file = rx!(r#"fileId["']?\s*:\s*["']([^"']+)"#);
        if !file.is_match(&s) {
            let meeting =
                first(rx!(r#"meeting_?id["']?\s*:\s*["']([^"']+)"#), &s).ok_or(Error::Protocol)?;
            let api = self.zoom_api("share-info", meeting)?;
            let result = zoom_result(&self.page(api)?.1)?;
            if result["canPlayFromShare"] == false {
                return Err(Error::Restricted);
            }
            let redirect = self
                .referer
                .join(string(&result["redirectUrl"])?)
                .map_err(|_| Error::InvalidUrl)?;
            (self.referer, s) = self.page(redirect)?;
        }
        let id = first(file, &s).ok_or(Error::Protocol)?;
        let mut api = self.zoom_api("info", id)?;
        api.query_pairs_mut().extend_pairs([
            ("canPlayFromShare", "true"),
            ("from", "share_recording_detail"),
            ("continueMode", "true"),
            ("componentName", "rec-play"),
            ("originRequestUrl", self.link.url.as_str()),
        ]);
        let result = zoom_result(&self.page(api)?.1)?;
        let recording = &result["recording"];
        let titles = [
            result["meet"]["topic"].as_str(),
            recording["displayFileName"].as_str(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
        let name = if titles.is_empty() {
            self.link.fid.clone()
        } else {
            titles.join(" - ")
        };
        self.info.name = format!("{name}.mp4");
        self.info.size = recording["fileSizeInMB"]
            .as_str()
            .and_then(|v| size(v, None));
        self.target(string(&result["viewMp4Url"])?)
    }
    fn zoom_api(&self, kind: &str, id: &str) -> Result<Url, Error> {
        let mut url = self
            .referer
            .join(&format!("/nws/recording/1.0/play/{kind}"))
            .map_err(|_| Error::InvalidUrl)?;
        url.path_segments_mut()
            .map_err(|()| Error::InvalidUrl)?
            .push(id);
        Ok(url)
    }
}
fn zoom_result(body: &str) -> Result<Value, Error> {
    let mut v = parse_json(body)?;
    if v["status"] == false {
        return Err(match v["errorCode"].as_u64() {
            Some(3301) => Error::NotFound,
            Some(3302) => Error::Restricted,
            _ => Error::Protocol,
        });
    }
    let r = v["result"].take();
    match r["componentName"].as_str() {
        Some("play-forbidden" | "vanity-url-check") => Err(Error::NotFound),
        Some("need-password") => Err(Error::Restricted),
        _ if r["hasValidToken"] == false => Err(Error::AccountRequired),
        _ => Ok(r),
    }
}
