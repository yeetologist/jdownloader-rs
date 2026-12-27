use super::{
    Error, File, HeaderMap, HeaderValue, Response, Url, Visit, decode, first, header, json, rx,
    safe_component,
};
use crate::hostweb::text::url_name;

fn extension(src: &str) -> &str {
    let path = src.split(['?', '#']).next().unwrap_or_default();
    first(rx!(r"(\.[a-z0-9]{2,5})$"), path).unwrap_or(".mp4")
}
fn source(b: &str) -> Option<&str> {
    rx!(r"<source\b[^>]+>").find_iter(b).find_map(|m| {
        let tag = m.as_str();
        if rx!(r#"type=["'](?:video/)?(?:mp4|flv)["']"#).is_match(tag) {
            first(rx!(r#"src=["']([^"']+)["']"#), tag)
        } else {
            None
        }
    })
}
fn best(b: &str, vivud: bool) -> Option<String> {
    let mut choices = Vec::new();
    if vivud {
        let data = json(first(rx!(r#""urls_CDN"\s*:\s*(\{.*?\})"#), b)?).ok()?;
        for (key, v) in data.as_object()? {
            if let (Some(label), Some(url)) = (first(rx!(r"(\d+)"), key), v.as_str()) {
                choices.push((label.parse().unwrap_or(0u64), url.to_owned()));
            }
        }
    } else {
        let data = json(first(rx!(r#"sources["']?\s*:\s*(\[.*?\])"#), b)?).ok()?;
        for v in data.as_array()? {
            let label = &v["label"];
            let q = label
                .as_u64()
                .or_else(|| first(rx!(r"(\d+)p"), label.as_str()?)?.parse().ok());
            if let (Some(q), Some(url)) = (q, v["file"].as_str()) {
                choices.push((q, url.to_owned()));
            }
        }
    }
    choices
        .into_iter()
        .filter(|(q, s)| *q > 0 && !s.is_empty() && !rx!(r"\.(m3u8|mpd)\b").is_match(s))
        .max_by_key(|(q, _)| *q)
        .map(|(_, s)| s)
}
impl Visit<'_> {
    pub(super) fn press(&mut self) -> Result<Option<Url>, Error> {
        self.info.name = format!("{}.mp4", self.link.fid);
        let api = self.endpoint(&format!(
            "https://public-api.wordpress.com/rest/v1.1/videos/{}",
            self.link.fid
        ))?;
        let b = match self.page(api) {
            Err(Error::Restricted) => return self.blocked(Error::Restricted),
            v => v?.1,
        };
        let data = json(&b)?;
        let src = data["original"].as_str();
        let ext = match src.map(extension) {
            Some(".flv") => ".flv",
            _ => ".mp4",
        };
        if let Some(title) = data["title"].as_str().filter(|v| !v.trim().is_empty()) {
            self.named(title, ext);
        } else {
            self.info.name = format!("{}{ext}", self.link.fid);
        }
        self.direct(src)
    }
    pub(super) fn video(&mut self, b: &str) -> Result<Option<Url>, Error> {
        let site = self.link.site;
        let path = self.link.url.path();
        if (site == "jizzbunker.com" && !path.contains(&self.link.fid))
            || (site == "boyztube.com" && !path.contains("/watch/"))
            || path.ends_with("/404.php")
        {
            return Err(Error::NotFound);
        }
        let slug = self
            .info
            .canonical
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .trim_end_matches(".html");
        let mut title = match site {
            "boyztube.com" => self.link.fid.replace('-', " "),
            "vivud.com" => first(rx!(r#""videoTitle"\s*:\s*("(?:\\.|[^"\\])*")"#), b)
                .and_then(|s| serde_json::from_str::<String>(s).ok())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| self.link.fid.clone()),
            "youramateurporn.com" => first(
                rx!(r#"property=["']og:title["']\s+content=["']([^"]+)""#),
                b,
            )
            .or_else(|| first(rx!(r"<title>([^<]+) \| YourAmateurPorn\.com</title>"), b))
            .map_or_else(
                || {
                    slug.rsplit_once('-')
                        .map_or(slug, |(t, _)| t)
                        .replace('-', " ")
                },
                str::to_owned,
            ),
            "luxuretv.com" | "homemoviestube.com" => standard_title(b, site).unwrap_or_else(|| {
                if site == "luxuretv.com" {
                    slug.rsplit_once('-').map_or(slug, |(t, _)| t)
                } else {
                    slug
                }
                .replace('-', " ")
            }),
            _ => slug.replace('-', " "),
        };
        if title.is_empty() {
            title.clone_from(&self.link.fid);
        }
        let src = match site {
            "luxuretv.com" | "homemoviestube.com" => self.script(b)?,
            "vivud.com" | "jizzbunker.com" => best(b, site == "vivud.com")
                .or_else(|| fallback(b, site == "vivud.com").map(str::to_owned)),
            _ => source(b).map(str::to_owned),
        };
        let ext = if site == "vivud.com" {
            src.as_deref().map_or(".mp4", extension)
        } else {
            ".mp4"
        };
        self.named(&title, ext);
        if src.is_none() && rx!(r"\.(m3u8|mpd)\b").is_match(b) {
            return self.blocked(Error::Unsupported);
        }
        self.direct(src.as_deref())
    }
    fn script(&mut self, b: &str) -> Result<Option<String>, Error> {
        if let Some(config) = first(
            rx!(r#"flashvars"?(?:\s*,|\s*=)\s*"[^"]*?(https?://[^/]+/playerConfig\.php[^&"<>]+)"#),
            b,
        ) {
            let (_, reply) = self.page(self.endpoint(&decode(config))?)?;
            let src = first(rx!(r"flvMask:(.*?)(?:%7C|;)"), &reply).ok_or(Error::NotFound)?;
            return Ok(Some(src.to_owned()));
        }
        Ok(first(rx!(r#"<source[^>]*src=["']([^"']+)"#), b).map(str::to_owned))
    }
    pub(super) fn rtl(&mut self, b: &str) -> Result<Option<Url>, Error> {
        let config = if let Some(cfg) =
            first(rx!(r"data-player-layer-cfg='([^']+)'"), b).or_else(|| {
                first(
                    rx!(r#"(?:var\s+videoinfo\s*=|"videoinfo"\s*:)\s*(\{.*?\})"#),
                    b,
                )
            }) {
            decode(cfg)
        } else {
            let mut headers = HeaderMap::new();
            headers.insert(
                "x-requested-with",
                HeaderValue::from_static("XMLHttpRequest"),
            );
            self.request(self.endpoint(&player(self.link.site, b)?)?, None, headers)?
                .1
        };
        let src = field(&config, "mp4url").ok_or(Error::Protocol)?;
        let mut title = ["headline1", "headline2"]
            .into_iter()
            .filter_map(|k| field(&config, k))
            .filter(|v| !v.is_empty() && v != "null")
            .collect::<Vec<_>>()
            .join(" - ");
        if title.is_empty() {
            title = self.link.fid.replace("cms/", "").replace(".html", "");
        }
        self.named(&title, extension(&src));
        self.target(&src)
    }
    pub(super) fn google(&mut self) -> Result<Option<Url>, Error> {
        if self.link.url.host_str() != Some("video.google.com") {
            "video".clone_into(&mut self.info.name);
            return self.target(self.link.url.as_str());
        }
        let (_, b) = self.page(self.link.url.clone())?;
        if !b.contains("googleplayer.swf") {
            return Err(Error::NotFound);
        }
        self.info.name = format!(
            "{}.flv",
            first(rx!(r"<title>(.*?)</title>"), &b)
                .filter(|v| *v != "301 Moved")
                .unwrap_or(&self.link.fid)
        );
        let src = if let Some(raw) = first(
            rx!(r"videoUrl\\x3d(https?://.*?\.googlevideo\.com/videoplayback.*?)\\x26thumbnailUrl"),
            &b,
        ) {
            raw.replace("\\x26", "&").replace("\\x3d", "=")
        } else {
            let (_, feed) = self.page(
                self.endpoint(&format!("/videofeed?fgvns=1&fai=1&docid={}", self.link.fid))?,
            )?;
            first(rx!(r#"<media:content url="(https?://[^"]+)""#), &feed)
                .ok_or(Error::Protocol)?
                .to_owned()
        };
        self.target(&percent_encoding::percent_decode_str(&src).decode_utf8_lossy())
    }
}
fn field(config: &str, key: &str) -> Option<String> {
    if let Ok(data) = json(config) {
        return Some(data[key].as_str()?.trim().to_owned());
    }
    rx!(r#"["']?(\w+)["']?\s*:\s*["']([^"']*)["']"#)
        .captures_iter(config)
        .find_map(|c| (c.get(1)?.as_str() == key).then(|| c[2].trim().replace("\\/", "/")))
}
fn player(site: &str, b: &str) -> Result<String, Error> {
    let base = format!("https://www.{site}/video/playerlayer/show/format/html/");
    if site == "kochbar.de" {
        let id = first(rx!(r"kbvideo:(\d+)"), b).ok_or(Error::NotFound)?;
        let playlist = first(rx!(r"playlist:'([^']+)'"), b).ok_or(Error::NotFound)?;
        return Ok(format!(
            "{base}contensobject/0/kbvideo/{id}/start/00:00:00:00/farbwelt//playlist/{playlist}/modul/"
        ));
    }
    let cfg = first(rx!(r"Playerlayer\.open\(\{([^}]+)\}"), b).ok_or(Error::NotFound)?;
    let params = rx!(r"([a-z0-9]+):\s*'?([a-z0-9:]+)")
        .captures_iter(cfg)
        .map(|c| format!("{}/{}", &c[1], &c[2]))
        .collect::<Vec<_>>()
        .join("/");
    Ok(format!("{base}{params}"))
}
fn standard_title(b: &str, site: &str) -> Option<String> {
    let title = first(rx!(r"<title>([^<>]+)</title>"), b)?;
    for sep in [" - ", " at "] {
        if let Some((name, suffix)) = title.rsplit_once(sep)
            && (suffix.eq_ignore_ascii_case(site)
                || sep == " at " && suffix.eq_ignore_ascii_case(site.split('.').next()?))
        {
            return Some(name.to_owned());
        }
    }
    None
}
fn fallback(b: &str, vivud: bool) -> Option<&str> {
    if vivud
        && let Some(src) = first(
            rx!(r#"['"]?(?:file|video|url)['"]?\s*:\s*['"](http[^'"]+)"#),
            b,
        )
    {
        return Some(src);
    }
    source(b)
        .or_else(|| first(rx!(r#"property="og:video" content="(http[^"]+)""#), b))
        .or_else(|| {
            first(
                rx!(r"sources\.push\(\{type:'video/mp4',src:'(http[^']+)"),
                b,
            )
        })
}
impl File {
    pub(super) fn google_name(&mut self, r: &Response) -> Result<(), Error> {
        if self.referer.host_str() == Some("video.google.com") {
            return Ok(());
        }
        let headers = r.headers();
        let ext = headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| first(rx!(r"^(?:video|image)/([a-z0-9]+)"), v))
            .unwrap_or("mp4");
        let query = |key: &str| {
            self.media
                .query_pairs()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.into_owned())
        };
        let name = headers
            .get(header::CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| first(rx!(r#"filename\*?=(?:UTF-8''|")?([^";]+)"#), v))
            .and_then(url_name)
            .or_else(|| {
                Some(format!(
                    "contentongoogle_{}_{}.{ext}",
                    query("id")?,
                    query("itag")?
                ))
            })
            .or_else(|| url_name(self.media.path_segments()?.next_back()?))
            .unwrap_or_else(|| format!("video.{ext}"));
        self.info.name = safe_component(&name).ok_or(Error::Protocol)?;
        Ok(())
    }
}
