use super::{
    Api, CancelToken, CookieJar, Error, File, HeaderMap, Info, Net, Url, Visit, first, header,
    header_value, hostweb, join, links, rx, safe_component, scope,
};
use serde_json::Value;
impl Visit<'_> {
    pub(super) fn media(&mut self, base: &Url, b: &str) -> Result<Option<Url>, Error> {
        match self.link.site {
            "1x.com" => {
                let images = rx!(
                    r#"id\s*=\s*["']img-(\d+)["'][^>]*src\s*=\s*["'](https?://[^/]+/images[^"']+)["']"#
                );
                let image = images
                    .captures_iter(b)
                    .find_map(|m| {
                        if m.get(1)?.as_str() == self.link.fid {
                            m.get(2)
                        } else {
                            None
                        }
                    })
                    .ok_or(Error::Protocol)?;
                let url = join(base, image.as_str())?;
                let ext = first(rx!(r"(\.[a-z0-9]{1,6})$"), url.path()).unwrap_or(".jpg");
                let title = first(rx!(r"<title>\s*(.*?)\s*</title>"), b).unwrap_or(&self.link.fid);
                self.info.name = format!("{title}{ext}");
                Ok(Some(url))
            }
            "orgasm.com" => {
                let title = first(rx!(r#"playerHeader">(.+?)</div>"#), b)
                    .or_else(|| first(rx!(r#"title:\s*"([^"]+)""#), b))
                    .ok_or(Error::NotFound)?;
                self.info.name = format!("{}.flv", title.trim());
                if self.download {
                    Err(Error::Unsupported)
                } else {
                    Ok(None)
                }
            }
            "film.bild.de" => {
                if !b.contains("window._videoJSON") {
                    return Err(Error::NotFound);
                }
                let title = first(rx!(r#""title"\s*:\s*"([^"]+)""#), b)
                    .ok_or(Error::Protocol)?
                    .trim();
                self.info.name = match first(rx!(r#""headline"\s*:\s*"([^"]+)""#), b) {
                    Some(sub) => format!("{title} - {}.mp4", sub.trim()),
                    None => format!("{title}.mp4"),
                };
                if !self.download {
                    return Ok(None);
                }
                let mp4 = rx!(
                    r#""src"\s*:\s*"(https?:[^"]+\.mp4(?:\?[^"]*)?)"\s*,\s*"type"\s*:\s*"video/mp4""#
                );
                let path = first(mp4, b).ok_or_else(|| {
                    if b.contains(".m3u8") {
                        Error::Unsupported
                    } else {
                        Error::Protocol
                    }
                })?;
                join(base, path).map(Some)
            }
            "reverbnation.com" => self.song(base, b),
            _ => self.brightcove(base, b).map(Some),
        }
    }
    fn song(&mut self, base: &Url, b: &str) -> Result<Option<Url>, Error> {
        let json = first(rx!(r"var config\s*=\s*(\{.*?\})\s*;"), b).ok_or(Error::Protocol)?;
        let config: Value = serde_json::from_str(json).map_err(|_| Error::Protocol)?;
        let song = &config["PRIMARY_SONG"];
        let Some(src) = song["url"].as_str().filter(|s| !s.is_empty()) else {
            return if self.download {
                Err(Error::Protocol)
            } else {
                Ok(None)
            };
        };
        let artist = song["artist"]["name"].as_str().ok_or(Error::Protocol)?;
        let title = song["name"].as_str().ok_or(Error::Protocol)?;
        self.info.name = format!("{artist}{title}.mp3");
        self.info.size = number(&song["duration"])
            .checked_mul(number(&song["bitrate"]))
            .and_then(|v| v.checked_mul(128))
            .filter(|v| *v > 0);
        join(base, src).map(Some)
    }
    fn brightcove(&mut self, base: &Url, b: &str) -> Result<Url, Error> {
        let account = first(
            rx!(r#"(?:data-account\s*=\s*["']|accountId&quot;:&quot;)(\d+)"#),
            b,
        )
        .ok_or(Error::NotFound)?;
        let video =
            first(rx!(r#"data-video-id\s*=\s*["']([^"'<>/]+)["']"#), b).ok_or(Error::NotFound)?;
        let script =
            rx!(r#"<script\s+src=["']((?:https:)?//players\.brightcove\.net/(\d+)/[^"']+)["']"#)
                .captures_iter(b)
                .find_map(|m| {
                    if m.get(2)?.as_str() == account {
                        Some(m.get(1)?.as_str())
                    } else {
                        None
                    }
                });
        let js = if let Some(src) = script {
            join(base, src)?
        } else {
            let player = first(
                rx!(r#"(?:data-player\s*=\s*["']|playerId&quot;:&quot;)([a-z0-9_-]+)"#),
                b,
            )
            .ok_or(Error::NotFound)?;
            join(
                base,
                &format!("https://players.brightcove.net/{account}/{player}_default/index.min.js"),
            )?
        };
        let js = hostweb::read_text(self.request(&js, None, HeaderMap::new())?)?;
        let key = first(rx!(r#"["']?policyKey["']?\s*:\s*["']([^"']+)["']"#), &js)
            .ok_or(Error::NotFound)?;
        let mut h = HeaderMap::new();
        h.insert(
            header::ACCEPT,
            header_value(&format!("application/json;pk={key}"))?,
        );
        let mut url = join(
            base,
            &format!("https://edge.api.brightcove.com/playback/v1/accounts/{account}/videos/"),
        )?;
        url.path_segments_mut()
            .map_err(|()| Error::Protocol)?
            .pop_if_empty()
            .push(video);
        let body = hostweb::read_text(self.request(&url, None, h)?)?;
        let json: Value = serde_json::from_str(&body).map_err(|_| Error::NotFound)?;
        self.quality(base, &json)
    }
    fn quality(&mut self, base: &Url, json: &Value) -> Result<Url, Error> {
        let sources = json["sources"].as_array().ok_or(Error::NotFound)?;
        let mut stream = false;
        let best = sources
            .iter()
            .filter_map(|s| {
                let src = s["src"].as_str()?;
                if rx!(r"\.(?:m3u8|mpd)\b|^rtmp").is_match(src)
                    || rx!(r"mpegurl|dash\+xml").is_match(s["type"].as_str().unwrap_or_default())
                {
                    stream = true;
                    return None;
                }
                let width = number(&s["width"]);
                let height = number(&s["height"]);
                let bytes = number(&s["size"]);
                let codec = s["codec"].as_str()?;
                (bytes > 0 && width > 0 && height > 0 && rx!(r"^https?://").is_match(src))
                    .then_some((bytes, width, height, codec, src))
            })
            .max_by_key(|e| e.0);
        let (bytes, w, h, codec, src) = best.ok_or(if stream {
            Error::Unsupported
        } else {
            Error::NotFound
        })?;
        let title = json["name"].as_str().ok_or(Error::Protocol)?;
        let stamp = json["published_at"].as_str().unwrap_or("null");
        let date = first(rx!(r"(\d{4}-\d\d-\d\d)"), stamp).unwrap_or(stamp);
        let publisher = json["link"]["url"]
            .as_str()
            .and_then(|s| first(rx!(r"^(?:https?://(?:www\.)?)?([^/]+)"), s))
            .unwrap_or(self.link.site);
        let publisher = publisher
            .rsplit_once('.')
            .map_or(publisher, |p| p.0)
            .replace('.', "_");
        self.info.name = format!("{date}_{publisher}_{title}_{w}x{h}_{codec}.mp4");
        self.info.id = format!("{title}_0_{w}_{h}");
        self.info.size = Some(bytes);
        join(base, src)
    }
}
fn number(v: &Value) -> u64 {
    v.as_u64()
        .or_else(|| v.as_str()?.parse().ok())
        .unwrap_or_default()
}

pub struct Hightail<'a> {
    pub space_id: &'a str,
    pub file_id: &'a str,
    pub version_id: &'a str,
    pub name: &'a str,
    pub size: u64,
}
impl Hightail<'_> {
    pub fn info(&self, url: &Url) -> Result<Info, Error> {
        let link = links::parse(url.as_str())?;
        if link.site != "hightail.com"
            || [self.space_id, self.file_id, self.version_id]
                .iter()
                .any(|s| !rx!(r"^[a-z0-9_-]+$").is_match(s))
        {
            return Err(Error::InvalidUrl);
        }
        Ok(Info {
            id: format!("hightail.com://{}{}", self.space_id, self.version_id),
            site: link.site,
            canonical: link.url.into(),
            name: safe_component(self.name).ok_or(Error::Protocol)?,
            size: Some(self.size),
            md5: None,
            resumable: true,
            max_chunks: super::MAX_CHUNKS,
        })
    }
    pub fn resolve(&self, url: &Url, cancel: &CancelToken) -> Result<File, Error> {
        let info = self.info(url)?;
        let api = Net::new(scope())?;
        let mut v = Visit {
            api: &api as &dyn Api,
            cancel,
            link: links::parse(url.as_str())?,
            info,
            download: true,
            post: None,
            premium: false,
            cookies: CookieJar::default(),
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| Error::Protocol)?
            .as_millis();
        let session = join(
            url,
            &format!("https://api.spaces.hightail.com/api/v1/auth/sessionInfo?cacheBuster={now}"),
        )?;
        let (_, body) = v.page(session)?;
        let json: Value = serde_json::from_str(&body).map_err(|_| Error::Protocol)?;
        if let Some(id) = json["sessionId"].as_str().filter(|v| !v.contains(';')) {
            v.cookies.set_domain("spaces.hightail.com", "sessionId", id);
        }
        let media = join(
            url,
            &format!(
                "https://download.spaces.hightail.com/api/v1/download/{}/{}/{}",
                self.space_id, self.file_id, self.version_id
            ),
        )?;
        Ok(File {
            info: v.info,
            media,
            referer: v.link.url,
            cookies: v.cookies,
            cancel: cancel.clone(),
            post: None,
            premium: false,
        })
    }
}
