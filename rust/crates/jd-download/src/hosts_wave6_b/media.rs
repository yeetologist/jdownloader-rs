use super::{Error, Url, Value, Visit, decode, first, number, rx};

fn named(name: &str, ext: &str) -> String {
    let name = name.trim();
    if name.to_ascii_lowercase().ends_with(ext) {
        name.to_owned()
    } else {
        format!("{name}{ext}")
    }
}

fn encoding(h: &str) -> Result<Option<String>, Error> {
    let Some(data) = first(rx!(r"dataEncodings\s*=\s*(\[.*?\])\s*;"), h) else {
        return Ok(None);
    };
    let entries: Vec<Value> = serde_json::from_str(data).map_err(|_| Error::Protocol)?;
    let mut best = None;
    let mut height = 0;
    for entry in entries {
        let Some(src) = entry["filename"].as_str() else {
            continue;
        };
        if rx!(r"\.(m3u8|mpd)\b").is_match(src) {
            continue;
        }
        let Some(q) = number(&entry["quality"]) else {
            continue;
        };
        if entry["quality"].is_number() {
            return Ok(Some(src.to_owned()));
        }
        if q > height {
            height = q;
            best = Some(src.to_owned());
        }
    }
    Ok(best)
}

impl Visit<'_> {
    pub(super) fn youjizz(&mut self, h: &str) -> Result<Option<Url>, Error> {
        let name = first(rx!(r"<h2>([^<]+)</h2>"), h)
            .filter(|n| !n.trim().is_empty())
            .or_else(|| first(rx!(r"<title>([^<]+)"), h))
            .or_else(|| first(rx!(r#"title1">([^<]+)"#), h))
            .unwrap_or_else(|| self.link.url.path().trim_start_matches('/'))
            .to_owned();
        let embed = first(
            rx!(r#"src=["'](https?://(?:www\.)?youjizz\.com/videos/embed/[0-9]+)"#),
            &decode(h),
        )
        .and_then(|s| Url::parse(s).ok())
        .ok_or(Error::NotFound)?;
        let (base, player) = self.page(embed)?;
        self.link.url = base;
        let src = if let Some(src) = encoding(&player)? {
            src
        } else if let Some(src) = first(
            rx!(r#"addVariable\("file"\s*,.*?"(https?://[^"]+\.flv[^"]*)""#),
            &player,
        )
        .or_else(|| first(rx!(r#"<source\s+src=["']([^"']+)"#), &player))
        .or_else(|| {
            first(
                rx!(r#"newLink\.setAttribute\('href'\s*,\s*'([^']+)"#),
                &player,
            )
        })
        .or_else(|| {
            first(
                rx!(r#""(https?://(?:mediax|cdn[a-z]\.videos)\.youjizz\.com/[^"]+\.flv[^"]*)""#),
                &player,
            )
        }) {
            src.to_owned()
        } else if let Some(src) = first(
            rx!(r#""(https?://[^/"]+/playlist\.php\?id=[0-9]+)"#),
            &player,
        ) {
            let (_, playlist) = self.page(Url::parse(src).map_err(|_| Error::Protocol)?)?;
            rx!(r#"<level[^>]+file="([^"]+)""#)
                .captures_iter(&playlist)
                .last()
                .and_then(|c| c.get(1))
                .ok_or(Error::Protocol)?
                .as_str()
                .replace("%252", "%2")
        } else if rx!(r"\.(m3u8|mpd)\b").is_match(&player) {
            return Err(Error::Unsupported);
        } else {
            return Err(Error::Protocol);
        };
        self.info.name = named(&name, if src.contains(".flv") { ".flv" } else { ".mp4" });
        self.target(&src)
    }

    pub(super) fn girlfriend(&mut self, h: &str) -> Result<Option<Url>, Error> {
        let path = self
            .link
            .url
            .path()
            .strip_prefix("/members/")
            .ok_or(Error::NotFound)?;
        let flv = rx!(r"file=[a-z]/[a-z0-9_-]+/[0-9]+\.flv").is_match(h);
        self.info.name = named(
            first(rx!(r#""name"\s*:\s*"([^"]+)""#), h).unwrap_or(&self.link.fid),
            if flv { ".flv" } else { ".mp4" },
        );
        if !self.download {
            return Ok(None);
        }
        if flv {
            return self.target(&format!(
                "https://girlfriendvideos.com/videos/{}.flv",
                path.trim_end_matches(".php")
            ));
        }
        self.target(
            first(rx!(r#"["'](/videos/[a-z0-9]/[a-z0-9_-]+/[0-9]+\.mp4)"#), h)
                .ok_or(Error::Protocol)?,
        )
    }

    pub(super) fn ivoox(&mut self, h: &str) -> Result<Option<Url>, Error> {
        let title = first(rx!(r#"og:title["'][^>]*content=["']([^"']+)"#), h)
            .or_else(|| {
                first(
                    rx!(r#"content=["']([^"']+)["'][^>]*(?:name|property)=["']og:title"#),
                    h,
                )
            })
            .unwrap_or(&self.link.fid);
        self.info.name = named(title.trim().trim_end_matches("en iVoox"), ".mp3");
        if let Some(c) = rx!(r#"audio_duration\s*=\s*['"]([0-9]+):([0-9]+)"#).captures(h) {
            let n = |i| c.get(i).and_then(|m| m.as_str().parse::<u64>().ok());
            self.info.size = n(1)
                .zip(n(2))
                .and_then(|(m, s)| m.checked_mul(60)?.checked_add(s)?.checked_mul(12288));
        }
        if let Some(src) = first(rx!(r#"downloadlink['"]\)\.load\(['"]([^"']+)"#), h) {
            let base = first(rx!(r#"<base[^>]+href=["']([^"']+)"#), h)
                .and_then(|s| self.link.url.join(s).ok())
                .unwrap_or_else(|| self.link.url.clone());
            let (_, body) = self.page(base.join(src).map_err(|_| Error::Protocol)?)?;
            return self.target(
                first(rx!(r#"downloadFollow\(event,\s*['"](https[^'"]+)"#), &body)
                    .ok_or(Error::Protocol)?,
            );
        }
        let src = rx!(r#"listen[^"'\s<>]*\.mp3"#)
            .find_iter(h)
            .map(|m| m.as_str())
            .find(|s| s.contains(&self.link.fid));
        match src {
            Some(s) => self.target(s),
            None => self.target(&format!("https://files.ivoox.com/listen/{}", self.link.fid)),
        }
    }

    pub(super) fn pixabay(&mut self, h: &str) -> Result<Option<Url>, Error> {
        if self.link.url.query().is_some() {
            return Err(Error::NotFound);
        }
        let title = first(
            rx!(r"<title>\s*([^<>]*?)\s*(?:-\s*Free \w+ on Pixabay)?\s*</title>"),
            h,
        )
        .unwrap_or(&self.link.fid);
        let src = first(
            rx!(r#"id=["']media_container["'][^>]*>\s*<img src=["'](https?://[^"']+)"#),
            h,
        )
        .or_else(|| first(rx!(r#"(https?://cdn[^<>"\s]+)\s+1\.333x"#), h))
        .or_else(|| first(rx!(r#"(https?://cdn[^<>"\s]+)\s+1x"#), h))
        .ok_or(Error::Protocol)?;
        let ext = first(rx!(r"(\.[a-z0-9]{2,5})(?:\?|$)"), src).unwrap_or(".jpg");
        self.info.name = named(title, ext);
        self.target(src)
    }

    pub(super) fn turbo(&mut self, h: &str) -> Result<Option<Url>, Error> {
        self.info.name = named(
            first(rx!(r"<title>([^<]+)"), h).unwrap_or(&self.link.fid),
            ".mp4",
        );
        if rx!(r#"data-hash=["'][^"']+\.(m3u8|mpd)"#).is_match(h) {
            self.blocked(Error::Unsupported)
        } else {
            self.blocked(Error::Protocol)
        }
    }
}
