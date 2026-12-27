use super::{Error, Url, Visit, decode, first, rx};
use scraper::{Html, Selector};

pub(super) fn apply_modified(
    info: &mut super::Info,
    headers: &super::HeaderMap,
) -> Result<(), Error> {
    let Some(modified) = headers
        .get(super::header::LAST_MODIFIED)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| httpdate::parse_http_date(v).ok())
    else {
        return Ok(());
    };
    let date = chrono::DateTime::<chrono::Utc>::from(modified);
    let name = rx!(r"^[0-9]{4}_[0-9]{2}_[0-9]{2}_").replace_all(&info.name, "");
    let (base, ext) = name.rsplit_once('.').ok_or(Error::Protocol)?;
    let ext = match headers
        .get(super::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
    {
        Some("image/jpeg") => "jpg",
        Some("image/png") => "png",
        Some("video/mp4") => "mp4",
        Some("video/webm") => "webm",
        _ => ext,
    };
    info.name = super::safe_component(&format!("{}_{base}.{ext}", date.format("%Y-%m-%d")))
        .ok_or(Error::Protocol)?;
    Ok(())
}

fn attr(html: &str, selector: &str, attribute: &str) -> Option<String> {
    let doc = Html::parse_document(html);
    doc.select(&Selector::parse(selector).ok()?)
        .find_map(|el| el.attr(attribute).map(str::to_owned))
}

fn mp4(html: &str) -> Option<String> {
    attr(html, "source[type='video/mp4']", "src")
}

impl Visit<'_> {
    pub(super) fn video(&mut self, mut html: String) -> Result<Option<Url>, Error> {
        let site = self.link.site;
        let mut source = mp4(&html);
        let mut slug =
            first(rx!(r"/video/[0-9]+/([a-z0-9-]+)"), self.link.url.path()).map(str::to_owned);
        if site == "yourporntube.com" && self.link.url.path().starts_with("/embed/") {
            if let Some(id) = first(rx!(r#"video_id\s*=\s*"([0-9]+)"#), &html)
                .or_else(|| first(rx!(r"/video/([0-9]+)"), &html))
            {
                self.info.id = format!("{site}://{id}");
            }
            if let Some(path) = first(rx!(r"(/video/[0-9]+(?:/[a-z0-9-]+/?)?)"), &html) {
                slug = first(rx!(r"/video/[0-9]+/([a-z0-9-]+)"), path).map(str::to_owned);
                if source
                    .as_ref()
                    .is_none_or(|s| !s.contains("md5=") || !s.contains("expires="))
                {
                    let next = self.link.url.join(path).map_err(|_| Error::InvalidUrl)?;
                    (self.link.url, html) = self.page(next)?;
                    source = mp4(&html);
                }
            }
        }
        let title = match site {
            "yourporntube.com" => attr(&html, "meta[property='og:description']", "content")
                .or_else(|| slug.map(|s| s.replace('-', " "))),
            "tokyvideo.com" => {
                if let Some(id) = first(rx!(r"/embed/([0-9]+)"), &html) {
                    self.info.id = format!("{site}://{id}");
                }
                attr(&html, "meta[property='og:title']", "content").or_else(|| {
                    first(
                        rx!(r#"global_tokyvideo_endcard_title\s*=\s*"([^"]+)""#),
                        &html,
                    )
                    .map(str::to_owned)
                })
            }
            "xiaoshenke.net" => return self.xiao(&html),
            "model-kartei.de" => return self.model(&html, source),
            "peekvids.com" => {
                let video =
                    decode(first(rx!(r"(<video\b.*?</video>)"), &html).ok_or(Error::Protocol)?);
                let best = rx!(r#"data-src(1080|720|480|360|240)=["']([^"']+)"#)
                    .captures_iter(&video)
                    .filter_map(|c| {
                        Some((c.get(1)?.as_str().parse::<u16>().ok()?, c.get(2)?.as_str()))
                    })
                    .filter(|(_, s)| !s.contains(".m3u8") && !s.contains(".mpd"))
                    .max_by_key(|(q, _)| *q);
                if let Some((_, s)) = best {
                    source = Some(s.to_owned());
                }
                first(rx!(r"<title>\s*([^<]+?)(?: - PeekVids)?\s*</title>"), &html)
                    .map(str::to_owned)
            }
            _ => None,
        };
        self.info.name = format!("{}.mp4", title.as_deref().unwrap_or(&self.link.fid).trim());
        self.target(source.as_deref().ok_or_else(|| missing(&html))?)
    }

    fn xiao(&mut self, html: &str) -> Result<Option<Url>, Error> {
        let id = first(rx!(r#"var\s*id\s*=\s*"([^"]+)""#), html).ok_or_else(|| missing(html))?;
        let quality = first(rx!(r#"var\s*quality\s*=\s*parseInt\("([0-9]+)"#), html)
            .ok_or(Error::NotFound)?
            .parse::<u32>()
            .map_err(|_| Error::Protocol)?;
        let (_, height) = [(8, 1080), (4, 720), (2, 480), (1, 360)]
            .into_iter()
            .find(|(bit, _)| quality & bit != 0)
            .ok_or(Error::Protocol)?;
        self.info.name.push_str(".mp4");
        self.target(&format!(
            "https://xiaoshenke.net/vid/{}/{height}",
            id.chars().rev().collect::<String>()
        ))
    }

    fn model(&mut self, html: &str, source: Option<String>) -> Result<Option<Url>, Error> {
        let title = attr(html, ".p-title a", "title").or_else(|| {
            first(
                rx!(r#"class="col c-3-2 vidHeader"[^>]*>\s*<h1>([^<]+)"#),
                html,
            )
            .map(str::to_owned)
        });
        let date = rx!(r#"([0-9]{4})([0-9]{2})([0-9]{2})/">\s*<span[^>]*class="date""#)
            .captures(html)
            .map(|c| {
                let mut date = String::new();
                c.expand("${1}_${2}_${3}", &mut date);
                date
            });
        let src = attr(html, "#gofullscreen", "src")
            .or(source)
            .or_else(|| attr(html, "source[type='video/webm']", "src"))
            .or_else(|| first(rx!(r#""(https?://[^"]+\.flv)""#), html).map(str::to_owned))
            .ok_or_else(|| missing(html))?;
        let target = self.target(&src)?;
        let ext = target
            .as_ref()
            .and_then(|u| first(rx!(r"\.(mp4|webm|flv|jpe?g|png|webp)$"), u.path()))
            .unwrap_or_else(|| {
                if self.link.url.path().starts_with("/video") {
                    "mp4"
                } else {
                    "jpg"
                }
            });
        let mut parts = Vec::new();
        if let Some(date) = date {
            parts.push(date);
        }
        parts.push(self.link.fid.clone());
        if let Some(title) = title {
            parts.push(title);
        }
        self.info.name = format!("{}.{ext}", parts.join("_"));
        Ok(target)
    }
}

fn missing(html: &str) -> Error {
    if rx!(r"\.m3u8|\.mpd|mpegurl|dash\+xml|data-hls-src").is_match(html) {
        Error::Unsupported
    } else {
        Error::Protocol
    }
}
