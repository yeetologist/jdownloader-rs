use super::{
    Error, HeaderMap, Url, Value, Visit, decode, first, number, parse_json, rx, string, wait,
};

impl Visit<'_> {
    pub(super) fn video(&mut self, p: &str) -> Result<Option<Url>, Error> {
        let p = &p.replace("\\/", "/");
        let fallback = self.link.fid.clone();
        let (title, src) = match self.link.site {
            "bitporno.to" => return self.bitporno(p),
            "web.de" => {
                if let Some(id) = first(rx!(r#"ui\.tifConfig\.coremid\s*=\s*["'](\d+)"#), p) {
                    self.info.id = format!("webde://video:{id}");
                }
                let title = first(rx!(r"<title>(.*?) [-|] WEB\.DE</title>"), p).map_or_else(
                    || self.link.url.path().replace(['/', '-'], " "),
                    str::to_owned,
                );
                let src =
                    first(rx!(r#""contentUrl"\s*:\s*"([^"]+)""#), p).ok_or(Error::NotFound)?;
                if !rx!(r"\.(mp4|m3u8|mpd)(?:\?|$)").is_match(src) {
                    return Err(Error::NotFound);
                }
                (title, Some(src))
            }
            "biguz.net" => {
                if rx!(r"This video was suspended").is_match(p) {
                    return Err(Error::NotFound);
                }
                if p.contains("escape(\"") {
                    return Err(Error::Restricted);
                }
                let title = self
                    .link
                    .url
                    .query_pairs()
                    .find(|(k, _)| k == "name")
                    .map(|(_, v)| v.replace('-', " "))
                    .or_else(|| {
                        first(rx!(r"<title>(.*?)\s*- biguz\.net</title>"), p)
                            .or_else(|| first(rx!(r"<h1>([^<]+)"), p))
                            .map(str::to_owned)
                    })
                    .unwrap_or(fallback);
                (title, source(p))
            }
            "aporntv.com" => {
                let title = first(rx!(r"sprite-icon_video_title[^>]*></span>([^<]+)"), p)
                    .map(str::to_owned)
                    .or_else(|| {
                        first(rx!(r"/video/(.+)-\d+\.html"), &self.info.canonical)
                            .map(|v| v.replace('-', " "))
                    })
                    .unwrap_or(fallback);
                (title, source(p))
            }
            "video.haberturk.com" => {
                let title = first(rx!(r#"class=["']baslik["']>([^<]+)"#), p)
                    .or_else(|| first(rx!(r#"og:title["'] content=["']([^"']+)"#), p))
                    .or_else(|| first(rx!(r"<title>(.*?) - Haber Videoları - Habertürk Video"), p))
                    .unwrap_or(&fallback);
                let src = first(rx!(r#"og:video:url["'] content=["']([^"']+)"#), p)
                    .or_else(|| first(rx!(r#"(?:file|url):\s*['"]([^'"]+)"#), p))
                    .or_else(|| first(rx!(r"&path=(https?://[^&]+)&"), p));
                if src.is_none()
                    && let Some(data) = first(rx!(r"data-ht='(.*?)'"), p)
                {
                    self.name_ext(title, "mp4");
                    let data = parse_json(&decode(data))?;
                    let best = data["ht_files"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|s| s["mp4"].as_array())
                        .flatten()
                        .filter_map(|v| Some((number(&v["name"])?, v["file"].as_str()?)))
                        .max_by_key(|v| v.0);
                    return self.target(best.ok_or(Error::Unsupported)?.1);
                }
                (
                    title.to_owned(),
                    src.or_else(|| first(rx!(r#""(https?://[^"]+\.mp4)""#), p)),
                )
            }
            _ => return Err(Error::InvalidUrl),
        };
        self.name_ext(&title, "mp4");
        self.stream(src, p)
    }

    fn stream(&self, src: Option<&str>, p: &str) -> Result<Option<Url>, Error> {
        if let Some(s) = src {
            return self.target(s);
        }
        if rx!(r"\.(m3u8|mpd)\b").is_match(p) {
            return self.blocked(Error::Unsupported);
        }
        self.blocked(Error::Protocol)
    }

    fn bitporno(&mut self, p: &str) -> Result<Option<Url>, Error> {
        let title = first(rx!(r"<title>(.*?)</title>"), p)
            .or_else(|| first(rx!(r#"itemprop="name" title="([^"]+)"#), p))
            .unwrap_or(&self.link.fid);
        let title = title.chars().take(212).collect::<String>();
        self.name_ext(&title, "mp4");
        if rx!(r"This video is still in encoding progress").is_match(p) {
            return self.blocked(wait(3600));
        }
        let url = self
            .link
            .url
            .join(&format!("/embed/{}", self.link.fid))
            .map_err(|_| Error::InvalidUrl)?;
        let (u, mut embed) = self.page(url)?;
        self.link.url = u;
        if let Some((u, b)) = self.form(&embed, "confirm")? {
            embed = self.request(u, b, HeaderMap::new())?.1;
        }
        let html = embed.replace("\\/", "/");
        let data =
            first(rx!(r#"sources"?\s*:\s*(\[.*?\])"#), &html).and_then(|s| parse_json(s).ok());
        let json = data
            .as_ref()
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| Some((quality(v["label"].as_str()), v["file"].as_str()?)));
        let tags = rx!(r"<source\b[^>]+>").find_iter(&html).filter_map(|m| {
            let tag = m.as_str();
            Some((
                quality(first(rx!(r#"data-res=['"]([^'"]+)"#), tag)),
                first(rx!(r#"src=['"]([^'"]+)"#), tag)?,
            ))
        });
        let best = json
            .chain(tags)
            .filter(|(_, s)| !rx!(r"\.(m3u8|mpd)\b").is_match(s))
            .max_by_key(|v| v.0)
            .map(|v| v.1);
        let direct = first(rx!(r#"file\s*:\s*["']([^"']+\.mp4)["']"#), p);
        self.stream(
            best.or(direct)
                .or_else(|| first(rx!(r#"file\s*:\s*["']([^"']+)["']"#), &html)),
            &html,
        )
    }

    pub(super) fn wsj(&mut self) -> Result<Option<Url>, Error> {
        let api=Url::parse(&format!("https://video-api.wsj.com/api-video/find_all_videos.asp?type=guid&count=1&query={}&fields=video174kMP4Url,video320kMP4Url,video664kMP4Url,video1264kMP4Url,video1864kMP4Url,video2564kMP4Url,hls,guid,name,formattedCreationDate",self.link.fid)).map_err(|_|Error::InvalidUrl)?;
        let (_, text) = self.page(api)?;
        if text.len() < 100 {
            return Err(Error::NotFound);
        }
        let response = parse_json(&text)?;
        let item = response.pointer("/items/0").ok_or(Error::NotFound)?;
        let src = item
            .as_object()
            .ok_or(Error::Protocol)?
            .iter()
            .filter_map(|(k, v)| {
                Some((
                    first(rx!(r"^video(\d+)kMP4Url$"), k)?.parse::<u32>().ok()?,
                    string(v).ok()?,
                ))
            })
            .max_by_key(|v| v.0);
        let Some((_, src)) = src else {
            return Err(if item["hls"].is_null() {
                Error::Protocol
            } else {
                Error::Unsupported
            });
        };
        let date = string(&item["formattedCreationDate"])?;
        let day = chrono::NaiveDate::parse_from_str(
            date.split_whitespace().next().ok_or(Error::Protocol)?,
            "%m/%d/%Y",
        )
        .map_or_else(|_| date.to_owned(), |d| d.to_string());
        let domain = self
            .link
            .url
            .host_str()
            .ok_or(Error::InvalidUrl)?
            .trim_start_matches("www.")
            .trim_end_matches(".com");
        let title = string(&item["name"])?;
        self.name_ext(&format!("{day}_{domain}_{}", title.trim()), "mp4");
        self.target(src)
    }
}
fn source(p: &str) -> Option<&str> {
    rx!(r"<source\b[^>]+>")
        .find_iter(p)
        .map(|m| m.as_str())
        .find(|tag| rx!(r"video/(mp4|flv)").is_match(tag))
        .and_then(|tag| first(rx!(r#"src=["']([^"']+)"#), tag))
}
fn quality(label: Option<&str>) -> u32 {
    let text = label.unwrap_or_default();
    if text.contains("Source") {
        return u32::MAX;
    }
    first(rx!(r"(\d+)"), text)
        .and_then(|s| s.parse().ok())
        .unwrap_or_default()
}
