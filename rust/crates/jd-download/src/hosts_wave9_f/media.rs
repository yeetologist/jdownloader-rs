use super::{Error, HeaderMap, HeaderValue, Url, Value, Visit, first, header, hostweb, rx, status};
use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
pub(super) fn placeholder(bytes: &[u8]) -> bool {
    bytes.len() == 106_684
        && bytes.starts_with(&[255, 216])
        && bytes
            .windows(9)
            .any(|b| b[0] == 255 && matches!(b[1], 192..=195) && b[5..] == [1, 131, 2, 72])
}
impl Visit<'_> {
    pub(super) fn image(&mut self, h: &str) -> Result<Option<Url>, Error> {
        let Some(src) = first(
            rx!(r#"<img\s+src=["']([^"']+)["'][^>]*style=["']max-width:100%; height:auto;"#),
            h,
        ) else {
            self.info.name = format!("{}.jpg", self.link.fid);
            return if self.download {
                Err(Error::Protocol)
            } else {
                Ok(None)
            };
        };
        let target = self.target(src)?.ok_or(Error::Protocol)?;
        let mut name = target
            .path()
            .rsplit('/')
            .next()
            .ok_or(Error::Protocol)?
            .to_owned();
        if let Some((position, tail)) = name.split_once('.')
            && let Ok(bytes) = STANDARD_NO_PAD.decode(position.trim_end_matches('='))
            && !bytes.is_empty()
            && bytes.iter().all(u8::is_ascii_digit)
        {
            name = format!("{}.{tail}", String::from_utf8_lossy(&bytes));
        }
        self.info.name = name;
        Ok(Some(target))
    }
    pub(super) fn twitter(&mut self, h: &str) -> Result<Option<Url>, Error> {
        let body = if let Some(src) =
            first(rx!(r#"name="twitter:amplify:vmap"\s+content="([^"]+)""#), h)
        {
            self.page(Url::parse(src).map_err(|_| Error::Protocol)?)?
        } else {
            h.to_owned()
        };
        self.info.name = format!("{}.mp4", self.link.fid.trim_end_matches(".vmap"));
        let src = first(
            rx!(r"<MediaFile[^>]*>\s*<!\[CDATA\[\s*(https?://[^\]]+\.mp4[^\]]*)\]\]>"),
            &body,
        )
        .or_else(|| {
            first(
                rx!(r#"property="og:video(?::url)?"\s+content="([^"]+)""#),
                &body,
            )
        })
        .ok_or(Error::Unsupported)?;
        self.target(src)
    }
    pub(super) fn vk(&mut self, h: &str) -> Result<Option<Url>, Error> {
        if self.link.url.path().starts_with("/doc") || self.link.url.path().starts_with("/s/") {
            let json = first(rx!(r"Docs\.initDoc\((\{.*?\})\)"), h).ok_or(Error::NotFound)?;
            let doc: Value = serde_json::from_str(json).map_err(|_| Error::Protocol)?;
            let src = doc["docUrl"].as_str().ok_or(Error::NotFound)?;
            self.info.name = first(rx!(r"<title>([^<]+)</title>"), h)
                .unwrap_or(&self.link.fid)
                .to_owned();
            return self.target(src);
        }
        let body = h.replace("\\/", "/");
        let quality = self
            .link
            .url
            .fragment()
            .and_then(|s| first(rx!(r"quality=(\d+)p"), s));
        let src = rx!(r#""url(\d+)"\s*:\s*"([^"]+)""#)
            .captures_iter(&body)
            .filter_map(|c| Some((c.get(1)?.as_str(), c.get(2)?.as_str())))
            .filter(|v| quality.is_none_or(|q| q == v.0))
            .max_by_key(|v| v.0.parse::<u32>().unwrap_or_default())
            .map(|v| v.1)
            .or_else(|| {
                first(rx!(r#"property="og:image"\s+content="([^"]+)""#), &body)
                    .filter(|_| self.link.url.path().starts_with("/photo"))
            })
            .or_else(|| {
                first(rx!(r#""(https?://[^"]+\.mp3[^"]*)""#), &body)
                    .filter(|_| self.link.url.path().starts_with("/audio"))
            })
            .ok_or(Error::Unsupported)?;
        let ext = first(rx!(r"(\.[a-z0-9]{3,4})(?:\?|$)"), src).unwrap_or(".mp4");
        self.info.name = format!("{}{ext}", self.link.fid);
        self.target(src)
    }
    pub(super) fn vsco(&mut self, h: &str) -> Result<Option<Url>, Error> {
        let raw = first(
            rx!(r"window\.__PRELOADED_STATE__\s*=\s*(\{.*?\});?\s*</script>"),
            h,
        )
        .unwrap_or(h);
        let root: Value = serde_json::from_str(&raw.replace(":undefined", ":null"))
            .map_err(|_| Error::Protocol)?;
        let media = &root["medias"]["byId"][&self.link.fid]["media"];
        if media.is_null() {
            return Err(Error::NotFound);
        }
        if media["playbackUrl"].as_str().is_some_and(|s| !s.is_empty()) {
            return Err(Error::Unsupported);
        }
        let video = media["isVideo"] == true;
        let src = media[if video { "videoUrl" } else { "responsiveUrl" }]
            .as_str()
            .ok_or(Error::Protocol)?;
        let user = self
            .link
            .url
            .path()
            .split('/')
            .nth(1)
            .ok_or(Error::Protocol)?;
        let ext = first(rx!(r"(\.[a-z0-9]{3,4})(?:\?|$)"), src).unwrap_or(if video {
            ".mp4"
        } else {
            ".jpg"
        });
        self.info.name = format!("{user}_{}{ext}", self.link.fid);
        if src.starts_with("http") || src.starts_with('/') {
            self.target(src)
        } else {
            self.target(&format!("https://{src}"))
        }
    }
    pub(super) fn mtv(&mut self) -> Result<Option<Url>, Error> {
        let id = self.link.fid.clone();
        let feed = self.page(
            Url::parse(&format!(
                "https://www.mtv.com/player/embed/AS3/rss/?uri={id}&ref=None"
            ))
            .map_err(|_| Error::Protocol)?,
        )?;
        let name = first(rx!(r"<(?:media:)?title>(?:<!\[CDATA\[)?([^<\]]+)"), &feed)
            .ok_or(Error::NotFound)?;
        self.info.name = format!("{name}.mp4");
        if !self.download {
            return Ok(None);
        }
        let body = self.page(
            Url::parse(&format!(
                "https://www.mtv.com/meta/context/mediaGen?uri={id}"
            ))
            .map_err(|_| Error::Protocol)?,
        )?;
        let src = rx!(r"<src>(https?://[^<]+)</src>")
            .captures_iter(&body)
            .filter_map(|c| Some(c.get(1)?.as_str()))
            .max_by_key(|src| {
                first(rx!(r"_(\d+)x\d+_"), src)
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or_default()
            })
            .ok_or(Error::Unsupported)?;
        self.target(src)
    }
    fn json_post(&self, path: &str, body: &Value) -> Result<Value, Error> {
        if self.cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let url = Url::parse(&format!(
            "https://api-prod.wesendit.com/web2/api/files/transfers/{path}"
        ))
        .map_err(|_| Error::Protocol)?;
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        let r = self
            .api
            .post(&url, &headers, body.to_string(), None)
            .map_err(|_| Error::Network)?;
        status(&r, self.link.site)?;
        serde_json::from_str(&hostweb::read_text(r)?).map_err(|_| Error::Protocol)
    }
    pub(super) fn transfer_link(&mut self) -> Result<Option<Url>, Error> {
        let id = &self.link.fid;
        let data = self.json_post("public/details", &serde_json::json!({"publicId":id}))?;
        let files = data["files"].as_array().ok_or(Error::Protocol)?;
        let file = match files.as_slice() {
            [] => return Err(Error::NotFound),
            [f] => f,
            _ => return Err(Error::Unsupported),
        };
        let file_id = file["id"].as_u64().ok_or(Error::Protocol)?;
        file["name"]
            .as_str()
            .ok_or(Error::Protocol)?
            .clone_into(&mut self.info.name);
        self.info.size = file["size"].as_u64();
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| Error::Io)?
            .as_millis();
        let url = Url::parse(&format!("https://www.wesendit.com/?timestamp={ts}"))
            .map_err(|_| Error::Protocol)?;
        let r = self
            .api
            .get(&url, &HeaderMap::new(), None)
            .map_err(|_| Error::Network)?;
        status(&r, self.link.site)?;
        let addr = r
            .headers()
            .get("cloudfront-viewer-address")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit_once(':'))
            .ok_or(Error::Protocol)?
            .0;
        let mut body = serde_json::json!({"downloaderIpAddress":addr,"fileId":file_id,"isDownloadAll":false,"publicId":id});
        if let Some(recipient) = first(
            rx!(r"^/(?:dl/)?[a-z0-9]+/([a-z0-9]+)/?$"),
            self.link.url.path(),
        ) {
            body["recipient"] = Value::from(recipient);
        }
        let result = self.json_post("download", &body)?;
        self.target(result["downloadUrl"].as_str().ok_or(Error::Protocol)?)
    }
}

impl Visit<'_> {
    pub(super) fn hamster(&self, h: &str) -> Result<Option<Url>, Error> {
        let raw = first(rx!(r"window\.initials\s*=\s*(\{.*?\})\s*;\s*</"), h).unwrap_or(h);
        let json: Value = serde_json::from_str(raw).map_err(|_| Error::Unsupported)?;
        let mut sources = Vec::new();
        if let Some(map) = json
            .pointer("/videoModel/sources/mp4")
            .and_then(Value::as_object)
        {
            for (quality, url) in map {
                if let Some(src) = url.as_str() {
                    sources.push((quality.as_str(), src));
                }
            }
        }
        for settings in ["xplayerSettings2", "xplayerSettings"] {
            for codec in ["mp4", "h264", "av1"] {
                if let Some(entries) = json[settings]["sources"]["standard"][codec].as_array() {
                    for entry in entries {
                        if let (Some(q), Some(src)) =
                            (entry["quality"].as_str(), entry["url"].as_str())
                        {
                            sources.push((q, src));
                        }
                    }
                }
            }
        }
        let src = sources
            .into_iter()
            .filter(|(_, s)| !s.contains(".m3u8") && !s.contains(".mpd"))
            .filter_map(|(q, s)| Some((q.trim_end_matches('p').parse::<u32>().ok()?, s)))
            .max_by_key(|v| v.0)
            .ok_or(Error::Unsupported)?
            .1;
        self.target(src)
    }
}
