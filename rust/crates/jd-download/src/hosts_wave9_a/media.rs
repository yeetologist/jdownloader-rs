use super::{Error, Url, Value, Visit, first, links, rx};
impl Visit<'_> {
    pub(super) fn media(&mut self, h: &str, id: &str) -> Result<Option<Url>, Error> {
        match self.link.site {
            "archivebate.com" => {
                if rx!(r">\s*This video has been deleted").is_match(h) {
                    return Err(Error::NotFound);
                }
                let title = first(rx!(r"<title>([^<]+)</title>"), h)
                    .unwrap_or(id)
                    .trim()
                    .trim_end_matches(", Archivebate");
                self.info.name = format!("{title}.mp4");
                if self.download {
                    self.page(
                        self.link
                            .url
                            .join(&format!("/embed/{id}"))
                            .map_err(|_| Error::Protocol)?,
                    )?;
                    return Err(Error::Unsupported);
                }
                Ok(None)
            }
            "aparat.com" => self.aparat(h, id),
            "baseshare.com" => self.song(h),
            "burningcamel.com" => self.camel(h, id),
            "bang.com" | "eroticavipclub.com" => self.preview(h),
            "bangbros.com" => {
                if !self.link.url.path().contains("/video") {
                    return Err(Error::NotFound);
                }
                let title =
                    first(rx!(r#"class="(?:vdo-hdd1|desTxt-hed)">([^<]+)"#), h).unwrap_or(id);
                self.info.name = format!("{title}.mp4");
                let src = first(rx!(r#"var\s*videoLink\s*=\s*['"](https?[^<>"']+)['"]"#), h)
                    .or_else(|| {
                        first(
                            rx!(r#"<source src=["'](?:https?:)?(//[^"']+/trailerx/[^"']+)["']"#),
                            h,
                        )
                    });
                self.target(src.ok_or(Error::AccountRequired)?)
            }
            site if links::vr(site) => self.trailer(h, id),
            site if links::booru(site) => self.image(h, id),
            _ => Err(Error::Unsupported),
        }
    }
    fn aparat(&mut self, h: &str, id: &str) -> Result<Option<Url>, Error> {
        let json: Value = serde_json::from_str(h).map_err(|_| Error::Protocol)?;
        let data = &json["data"];
        if matches!(data["status"].as_u64(), Some(404 | 410)) {
            return Err(Error::NotFound);
        }
        if data["type"] != "VideoShow" {
            return Err(Error::Unsupported);
        }
        let attrs = &data["attributes"];
        let title = attrs["title"]
            .as_str()
            .filter(|t| !t.is_empty())
            .unwrap_or(id)
            .trim();
        let (_, profile, src) = attrs["file_link_all"]
            .as_array()
            .ok_or(Error::Protocol)?
            .iter()
            .filter_map(|q| {
                let profile = q["profile"].as_str()?;
                let height = profile.strip_suffix(['p', 'P'])?.parse::<u32>().ok()?;
                Some((height, profile, q["urls"][0].as_str()?))
            })
            .max_by_key(|x| x.0)
            .ok_or(Error::Unsupported)?;
        self.info.name = format!("{title}_{profile}.mp4");
        self.target(src)
    }
    fn song(&mut self, h: &str) -> Result<Option<Url>, Error> {
        let page;
        let h = if self.link.url.path().starts_with("/songs/embed/") {
            let normal = first(
                rx!(r#"(https?://(?:www\.)?baseshare\.com/[^/"'<>]+/songs/[^/"'<>]+/[0-9]+/?)"#),
                h,
            )
            .ok_or(Error::NotFound)?;
            page = self.page(Url::parse(normal).map_err(|_| Error::InvalidUrl)?)?;
            &page
        } else {
            h
        };
        if !links::is_file(self.link.url.as_str()) {
            return Err(Error::NotFound);
        }
        let artist = first(rx!("<h1>([^<>]*)</h1>"), h)
            .ok_or(Error::Protocol)?
            .trim();
        let title = first(rx!("<h2>([^<>]*)</h2>"), h)
            .ok_or(Error::Protocol)?
            .trim()
            .trim_end_matches(".mp3");
        self.info.name = format!("{artist} - {title}.mp3");
        self.target(
            first(rx!(r#"(/uploads/(?:songs|zips)/[^<>"']+?\.mp3)["']"#), h)
                .ok_or(Error::Protocol)?,
        )
    }
    fn camel(&mut self, h: &str, id: &str) -> Result<Option<Url>, Error> {
        if !links::is_file(self.link.url.as_str()) {
            return Err(Error::NotFound);
        }
        self.info.name = format!("{}.mp4", id.replace('-', " ").trim());
        if let Some(c) = rx!(r#"createPlayer\("([^"]+)","https?://[^"]*","([^"]*)""#).captures(h) {
            let src = c.get(1).ok_or(Error::Protocol)?.as_str();
            let token = c.get(2).ok_or(Error::Protocol)?.as_str();
            return self.target(&format!("{src}?start=0&id=videoplayer&client=FLASH%20WIN%2010,3,181,26&version=4.2.95&width=662&token={token}"));
        }
        first(
            rx!(r#"(https?://burningcamel\.com/media/videos/[^"']+)"#),
            h,
        )
        .map_or(Ok(None), |s| self.target(s))
    }
    fn image(&mut self, h: &str, id: &str) -> Result<Option<Url>, Error> {
        if h.encode_utf16().count() <= 100 || !self.link.url.as_str().contains(id) {
            return Err(Error::NotFound);
        }
        let src = first(rx!(r#"["']([^"']+)["']\s+id=["']image["']"#), h)
            .or_else(|| {
                first(
                    rx!(r#"(https?://img\.booru\.org//images/[0-9]+/[^"']+)"#),
                    h,
                )
            })
            .or_else(|| first(rx!(r#"<source\s+[^>]*src\s*=\s*["']?([^"' >]+)"#), h));
        let name = first(rx!("<title>([^<>]+)</title>"), h)
            .map_or_else(|| id.to_owned(), |t| format!("{id}_{}", t.trim()));
        let ext = src
            .and_then(|s| first(rx!(r"\.([a-z0-9]{2,5})(?:[?#]|$)"), s))
            .unwrap_or("jpg");
        self.info.name = format!("{name}.{ext}");
        src.map_or(Ok(None), |s| self.target(s))
    }
    fn trailer(&mut self, h: &str, id: &str) -> Result<Option<Url>, Error> {
        let title = self
            .link
            .url
            .path()
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .and_then(|s| s.rsplit_once('-'))
            .map_or(id, |p| p.0)
            .replace('_', " ");
        self.info.name = format!("{id}_{title}.mp4");
        let page;
        let src = if h.contains(&format!("{id}/trailer/")) {
            let mut url = self.link.url.clone();
            url.set_path(&format!("{}/trailer/", url.path().trim_end_matches('/')));
            page = self.page(url)?;
            rx!(r#"<source[^<]*?src=["']([^"']+)["'][^<]*?type=["']video/mp4["']"#)
                .captures_iter(&page)
                .filter_map(|c| c.get(1).map(|m| m.as_str()))
                .last()
        } else {
            first(rx!(r#"(https?://[^"'<>\s]+\.mp4(?:\?[^"'<>\s]*)?)"#), h)
        };
        match src {
            Some(s) => self.target(s),
            None if !self.download => Ok(None),
            None if h.contains(".m3u8") => Err(Error::Unsupported),
            None => Err(Error::AccountRequired),
        }
    }
    fn preview(&mut self, h: &str) -> Result<Option<Url>, Error> {
        if h.contains("data-age-guard") {
            return Err(Error::Restricted);
        }
        for c in rx!(r#"<script[^>]+type=["']application/ld\+json["'][^>]*>(.*?)</script>"#)
            .captures_iter(h)
        {
            let Some(obj) = c
                .get(1)
                .and_then(|m| serde_json::from_str::<Value>(m.as_str()).ok())
            else {
                continue;
            };
            if obj["@type"] == "VideoObject" {
                self.info.name = format!("{}.mp4", obj["name"].as_str().ok_or(Error::Protocol)?);
                return self.target(obj["contentUrl"].as_str().ok_or(Error::Protocol)?);
            }
        }
        Err(Error::AccountRequired)
    }
}
