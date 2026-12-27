use super::{
    Crawler, Entry, Error, Page, Result, Url, Value, field, json, leaf, number, parse_http_url,
    required, rx, url,
};

fn extension(u: &Url) -> Option<&str> {
    leaf(u).rsplit_once('.').map(|(_, ext)| ext)
}
impl Crawler<'_> {
    fn named(&mut self, raw: &Value, name: String) -> Result<()> {
        self.push(Entry::new(url(field(raw)?)?).with_name(Some(name)));
        Ok(())
    }
    pub(super) fn cat(&mut self, u: &Url) -> Result<()> {
        let kind = required(rx!(r"/(audio|video)/\d+/$"), u.path())?;
        let id = leaf(u);
        let data = json(
            &self
                .get(&url(&format!(
                    "https://dinamics.ccma.cat/pvideo/media.jsp?media={kind}&version=0s&idint={id}"
                ))?)?
                .body,
        )?;
        let info = &data["informacio"];
        let title = format!("{} - {}", field(&info["programa"])?, field(&info["titol"])?);
        self.title = Some(title.clone());
        let media = &data["media"];
        let mut single = None;
        if let Some(qualities) = media["url"].as_array() {
            for q in qualities {
                let label = field(&q["label"])?;
                if !label.eq_ignore_ascii_case("dash") {
                    let stem = format!("{title}_{label}");
                    self.named(&q["file"], format!("{stem}.mp4"))?;
                    if qualities.len() == 1 {
                        single = Some(stem);
                    }
                }
            }
        } else if kind.eq_ignore_ascii_case("audio") && !media.is_null() {
            self.named(
                &media["url"],
                format!("{title}.{}", field(&media["format"])?.to_lowercase()),
            )?;
        }
        for sub in data["subtitols"].as_array().into_iter().flatten() {
            let ext = field(&sub["format"])?;
            let name = if let Some(stem) = &single {
                format!("{stem}.{}.{ext}", field(&sub["iso"])?)
            } else {
                format!("{title}.{ext}")
            };
            self.named(&sub["url"], name)?;
        }
        if let Some(raw) = data["imatges"]["url"].as_str() {
            let image = url(raw)?;
            let name = format!(
                "{}.{}",
                single.as_ref().unwrap_or(&title),
                extension(&image).unwrap_or("jpg")
            );
            self.push(Entry::new(image).with_name(Some(name)));
        }
        Ok(())
    }

    pub(super) fn three_q(&mut self, u: &Url) -> Result<()> {
        let mut config = u.clone();
        config.set_path(&format!("/config/{}", leaf(u)));
        let data = json(&self.get(&config)?.body)?;
        if field(&data["streamContent"])?.eq_ignore_ascii_case("live") {
            return Err(Error::Unsupported);
        }
        let uploaded = required(rx!(r"^(\d{4}-\d{2}-\d{2})"), field(&data["upload_date"])?)?;
        let title = format!("{uploaded}_{}", field(&data["title"])?);
        let mut best = None;
        let mut max = -1;
        for item in data["sources"]["progressive"]
            .as_array()
            .ok_or(Error::Protocol)?
        {
            let height = item["height"].as_i64().ok_or(Error::Protocol)?;
            let (score, ext) = match item["type"].as_str() {
                Some("audio/mp3" | "audio/mpeg") => (100, Some("mp3")),
                Some("audio/ogg") => (200, Some("ogg")),
                Some("audio/aac") => (300, Some("aac")),
                Some("video/mp4") => (0, Some("mp4")),
                Some("video/webm") => (0, Some("webm")),
                _ => (0, None),
            };
            let quality = if height > 0 { height } else { score };
            if quality > max {
                let src = url(field(&item["src"])?)?;
                let suffix = ext.or_else(|| extension(&src)).unwrap_or("mp4");
                let name = format!("{title}_{height}p.{suffix}");
                best = Some(Entry::new(src).with_name(Some(name)));
                max = quality;
            }
        }
        self.push(best.ok_or(Error::Empty)?);
        self.title = Some(title);
        Ok(())
    }

    pub(super) fn adobe(&mut self, p: &Page) -> Result<()> {
        let embed;
        let body = if p.url.path().starts_with("/watch/") {
            if !p.body.contains("/player/player.swf") {
                return Err(Error::NotFound);
            }
            let path = required(rx!(r#"tv\.adobe\.com/embed/([^<>"]+)""#), &p.body)?;
            embed = self.get(&url(&format!("https://tv.adobe.com/embed/{path}"))?)?;
            &embed.body
        } else {
            &p.body
        };
        if body.contains("Staged video playback forbidden") {
            return Err(Error::NotFound);
        }
        let data = json(required(rx!(r"var bridge\s*=\s*(\{.*?\});"), body)?)?;
        self.title = data["title"].as_str().map(str::to_owned).or_else(|| {
            p.url
                .path()
                .strip_prefix("/watch/")
                .map(|s| s.replace('/', "_"))
        });
        for source in data["sources"].as_array().ok_or(Error::Protocol)? {
            if let Some(link) = source["fsrc"]
                .as_str()
                .and_then(|raw| parse_http_url(raw, None))
            {
                let rate =
                    number(&source["bitrate"]).map_or_else(|| "-1".to_owned(), |v| v.to_string());
                let name = self
                    .title
                    .as_ref()
                    .map(|t| format!("{t} - {rate}.{}", extension(&link).unwrap_or("mp4")));
                self.push(Entry::new(link).with_name(name));
            }
        }
        Ok(())
    }
}
