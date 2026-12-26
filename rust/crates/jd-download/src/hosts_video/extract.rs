use super::{Error, Info, Link, Url, decode, first, rx, safe_component, validate_media};
use crate::hostweb::text::size;
use serde_json::Value;

#[derive(Default)]
pub(super) struct Player {
    pub title: Option<String>,
    pub size: Option<u64>,
    pub definitions: Vec<Url>,
    pub adaptive: bool,
    pub best: Option<(u32, Url, Option<u64>)>,
    invalid: bool,
}

fn height(s: &str) -> u32 {
    if s.eq_ignore_ascii_case("4k") {
        return 2160;
    }
    first(
        rx!(r"(2160|1440|1080|720|576|540|480|360|320|240|180|144)(?:p|[^0-9]|$)"),
        s,
    )
    .and_then(|v| v.parse().ok())
    .unwrap_or_default()
}

fn field<'a>(obj: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| obj.get(k)?.as_str().filter(|s| !s.is_empty()))
}

fn json(input: &str) -> Option<Value> {
    serde_json::Deserializer::from_str(input.trim_start())
        .into_iter()
        .next()?
        .ok()
}

impl Player {
    pub fn offer(&mut self, base: &Url, raw: &str, q: u32, bytes: Option<u64>) {
        if raw.is_empty() {
            return;
        }
        let Ok(url) = base.join(&decode(raw)) else {
            return;
        };
        if rx!(r"\.(?:m3u8|mpd)(?:$|[?#])").is_match(url.as_str()) {
            self.adaptive = true;
            return;
        }
        let Some(host) = base.host_str().and_then(super::links::page_host) else {
            self.invalid = true;
            return;
        };
        if validate_media(host, &url).is_err() {
            self.invalid = true;
            return;
        }
        let q = if q == 0 { height(url.path()) } else { q };
        if self.best.as_ref().is_none_or(|(h, _, _)| q > *h) {
            self.best = Some((q, url, bytes));
        }
    }

    pub fn finish(&self, link: &Link) -> Result<(Info, Url), Error> {
        let Some((_, url, bytes)) = &self.best else {
            return Err(if self.invalid {
                Error::Invalid
            } else if self.adaptive || link.host == "hanime.tv" {
                Error::Unsupported
            } else if link.host == "streamable.com" {
                Error::Missing
            } else {
                Error::Invalid
            });
        };
        let ext = first(rx!(r"\.(webm|flv|gif|png|jpe?g|webp)$"), url.path()).unwrap_or("mp4");
        let mut info = self.metadata(link, ext)?;
        info.size = bytes.or(info.size);
        Ok((info, url.clone()))
    }

    pub fn metadata(&self, link: &Link, ext: &str) -> Result<Info, Error> {
        let title = self.title.as_deref().unwrap_or(&link.id).trim();
        let suffix = rx!(
            r"\s+(?:\| Streamable|- TNAFlix Porn Videos|[-|] xHamster.*|[-|] Pornhub.*|[-|] EPORNER.*)$"
        );
        let title = suffix.replace_all(title, "");
        let name = if rx!(r"\.(mp4|webm|flv|gif|png|jpe?g|webp)$").is_match(&title) {
            title.into_owned()
        } else {
            format!("{title}.{ext}")
        };
        Ok(Info {
            name: safe_component(&name).ok_or(Error::Invalid)?,
            size: self.size,
            available: true,
        })
    }

    pub fn scan(&mut self, base: &Url, body: &str) {
        if let Some(obj) = json(body) {
            self.walk(base, &obj, 0, 0);
            return;
        }
        let scripts = rx!(
            r#"(?:mediaDefinitions?|playervars|stream_data|flashvars(?:_\d+)?|sources|xplayerSettings2?|initials|__NUXT__|videoEntity|files|streams)["']?\s*[:=]\s*|self\.__next_f\.push\(|<script[^>]*application/(?:ld\+)?json[^>]*>"#
        );
        for m in scripts.find_iter(body).take(64) {
            if let Some(value) = json(&body[m.end()..]) {
                self.walk(base, &value, 0, 0);
            }
        }
        self.html(base, body);
    }

    fn entry(&mut self, base: &Url, obj: &Value, q: u32) {
        if self.title.is_none() {
            self.title = field(
                obj,
                &[
                    "video_name",
                    "video_title",
                    "original_filename",
                    "filename",
                    "sf_name",
                    "cd_value",
                    "title",
                    "name",
                ],
            )
            .map(decode);
        }
        let quality = ["height", "quality", "labelShort", "label"]
            .iter()
            .filter_map(|k| obj.get(k))
            .map(|v| height(&v.to_string()))
            .find(|v| *v > 0)
            .unwrap_or(q);
        let bytes = ["videoSize", "filesize", "size"]
            .iter()
            .find_map(|k| {
                let v = obj.get(k)?;
                v.as_u64().or_else(|| v.as_str()?.parse().ok())
            })
            .filter(|n| *n > 0);
        if let Some(raw) = field(
            obj,
            &["videoUrl", "media_url", "contentUrl", "src", "file", "url"],
        ) {
            if obj.get("videoUrl").is_some()
                && !rx!(r"\.(mp4|webm|flv|mpd|m3u8)(?:$|[?#])").is_match(raw)
                && (obj.get("format").and_then(Value::as_str) == Some("mp4")
                    || raw.contains("get_media")
                    || raw.contains("getVideo"))
            {
                if let Ok(url) = base.join(raw)
                    && !self.definitions.contains(&url)
                {
                    self.definitions.push(url);
                }
            } else if obj.get("url").is_none()
                || quality > 0
                || obj.get("size").is_some()
                || obj.get("success").is_some()
                || rx!(r"\.(mp4|webm|flv|mpd|m3u8)(?:$|[?#])").is_match(raw)
            {
                self.offer(base, raw, quality, bytes);
            }
        }
    }
    fn walk(&mut self, base: &Url, obj: &Value, q: u32, depth: u8) {
        if depth > 40 {
            return;
        }
        match obj {
            Value::Array(a) => {
                for item in a {
                    self.walk(base, item, q, depth + 1);
                }
            }
            Value::Object(map) => {
                if matches!(
                    field(obj, &["format", "type"]),
                    Some("hls" | "dash" | "application/x-mpegURL")
                ) {
                    self.adaptive = true;
                    return;
                }
                self.entry(base, obj, q);
                for (key, value) in map {
                    if matches!(key.as_str(), "hls" | "hls_resources" | "dash" | "m3u8") {
                        self.adaptive = true;
                        continue;
                    }
                    if matches!(
                        key.as_str(),
                        "ads"
                            | "poster"
                            | "thumbnail"
                            | "related"
                            | "recommendations"
                            | "preview"
                            | "trailer"
                            | "image"
                    ) {
                        continue;
                    }
                    let h = height(key);
                    if value.is_object()
                        || value.is_array()
                        || h > 0
                        || matches!(key.as_str(), "mp4" | "h264" | "av1")
                    {
                        self.walk(base, value, if h > 0 { h } else { q }, depth + 1);
                    }
                }
            }
            Value::String(s) => {
                if let Some(i) = s.find(['{', '['])
                    && let Some(value) = json(&s[i..])
                {
                    self.walk(base, &value, q, depth + 1);
                } else if q > 0 || rx!(r"\.(mp4|webm|m3u8|mpd)(?:$|[?#])").is_match(s) {
                    self.offer(base, s, q, None);
                }
            }
            _ => {}
        }
    }

    fn html(&mut self, base: &Url, body: &str) {
        if self.title.is_none() {
            let titles = [
                rx!(
                    r#"(?:id=["'](?:fileName|videoTitle)["'][^>]*>|<h1[^>]*>(?:Download )?)([^<]+)"#
                ),
                rx!(
                    r#"(?:og:title["'][^>]*content=|(?:videoTitle|video_title|originalFilename|filename)["']?\s*[:=]\s*|data-gif-title=)["']([^"']+)"#
                ),
                rx!(r"<title[^>]*>([^<]+)"),
            ];
            self.title = titles.iter().find_map(|re| first(re, body)).map(decode);
        }
        if self.size.is_none() {
            let bytes = rx!(
                r#"(?:(?:fileSizeBytes|videoSize)["'][^>]*>|Size\s*</td>\s*<td>)\s*([0-9][^<]*)"#
            );
            self.size = first(bytes, body).and_then(|s| size(s, Some(true)));
        }
        for tag in rx!(r"<(?:source|video)\b[^>]*>").find_iter(body) {
            let tag = tag.as_str();
            if rx!(r"mpegurl|dash\+xml").is_match(tag) {
                self.adaptive = true;
                continue;
            }
            if let Some(src) = first(rx!(r#"\bsrc\s*=\s*["']([^"']+)"#), tag) {
                let q = first(rx!(r#"(?:size|res|label|height)\s*=\s*["']([^"']+)"#), tag)
                    .map_or(0, height);
                self.offer(base, src, q, None);
            }
        }
        let links = rx!(
            r#"(?:href|data-url|data-webm|data-gif|data-fallback|stream_url_\w+|quality_\d+p|contentUrl|twitter:player:stream["'][^>]*content)["']?\s*[:=]\s*["']([^"']+)["']([^<>]*>\s*Download(?: Video| in \d+)?)?"#
        );
        for cap in links.captures_iter(body) {
            let Some(raw) = cap.get(1) else { continue };
            let raw = raw.as_str().replace("\\/", "/");
            if cap[0].starts_with("href") && raw.starts_with("/download?file=") {
                continue;
            }
            if cap[0].starts_with("href")
                && cap.get(2).is_none()
                && !rx!(r"\.(mp4|webm|m3u8|mpd)(?:$|[?#])").is_match(&raw)
            {
                continue;
            }
            self.offer(base, &raw, height(&cap[0]), None);
        }
        if base.path().starts_with("/photo/")
            && let Some(src) = first(
                rx!(
                    r#"(?:id=["']photoImageSection["'][^>]*>\s*<img |class=["']mainphoto["'] )[^>]*src=["']([^"']+)"#
                ),
                body,
            )
        {
            self.offer(base, src, 0, None);
        }
    }
}
