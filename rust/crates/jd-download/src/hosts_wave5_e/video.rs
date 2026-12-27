use super::{
    Error, File, HeaderMap, HeaderValue, Url, Visit, decode, files, first, header, json, length, rx,
};
impl Visit<'_> {
    pub(super) fn video(&mut self, s: &str) -> Result<Option<Url>, Error> {
        self.info.name.push_str(".mp4");
        let (title, src) = match self.link.site {
            "fux.com" | "4tube.com" => return self.fux(s),
            "eltrecetv.com.ar" => return self.eltrece(s),
            "hqwo.cc" => return self.hqwo(s),
            "hotscope.tv" => (
                first(rx!(r#""name"\s*:\s*"([^"]+)"#), s),
                first(rx!(r#""contentUrl"\s*:\s*"([^"]+)"#), s),
            ),
            "hdpussy.xxx" if s.is_empty() => return Ok(Some(self.link.url.clone())),
            "hdpussy.xxx" => {
                let title = first(rx!(r#"class=["']title-box["']>([^<]+)"#), s)
                    .or_else(|| first(rx!(r"<title>([^<]+?)\| HD Pussy XXX"), s));
                let src = first(rx!(r#"file\s*:\s*["']([^"']+)"#), s).or_else(|| {
                    first(
                        rx!(r#"<source\s+src=["']([^"']+)["']\s+type=["']video/mp4"#),
                        s,
                    )
                });
                if src.is_some_and(|u| !u.starts_with("http")) {
                    return Err(Error::NotFound);
                }
                (title, src)
            }
            _ => return Err(Error::InvalidUrl),
        };
        if let Some(title) = title {
            let ext = src
                .and_then(|u| first(rx!(r"\.(mp4|flv|m4v|webm|mov)(?:\?|$)"), u))
                .unwrap_or("mp4");
            self.info.name = format!("{}.{ext}", title.trim());
        }
        if let Some(u) = src {
            self.target(&u.replace("\\/", "/"))
        } else {
            self.blocked(Error::Protocol)
        }
    }
    fn eltrece(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let url = if let Some(path) = first(rx!(r"(playerId/[a-z0-9_-]+/contentId/[0-9]+)"), s) {
            format!("https://api.vodgc.net/player/conf/{path}")
        } else {
            let id = first(rx!(r#"data-content-id=["']([0-9]+)"#), s).ok_or(Error::NotFound)?;
            format!("https://genoa-player-api.vodgc.net/content/{id}")
        };
        let data = json(&self.page(Url::parse(&url).map_err(|_| Error::Protocol)?)?.1)?;
        let subtitle = first(rx!(r#"class=["']article__dropline["'][^>]*>([^<]+)"#), s);
        let title = [data["video_name"].as_str(), subtitle]
            .into_iter()
            .flatten()
            .map(str::trim)
            .collect::<Vec<_>>()
            .join(" - ");
        if !title.is_empty() {
            self.info.name = format!("{title}.mp4");
        }
        let mut adaptive = false;
        for list in ["qualities_array", "sources"] {
            for item in data[list].as_array().into_iter().flatten() {
                if let Some(src) = item["src"].as_str() {
                    match self.target(src) {
                        Err(Error::Unsupported) => adaptive = true,
                        result => return result,
                    }
                }
            }
        }
        if adaptive || data["m3u8_url"].is_string() {
            Err(Error::Unsupported)
        } else {
            self.blocked(Error::Protocol)
        }
    }
    fn hqwo(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let mut text = s.to_owned();
        if let Some(u) = first(rx!(r#"['"](https?://[^/]+/runplayer/[^"'<>]+)"#), s) {
            (self.link.url, text) = self.page(self.target(u)?.ok_or(Error::Protocol)?)?;
        }
        if let Some(data) = first(rx!(r"play\((\[.*?\])"), &text).and_then(|v| json(v).ok()) {
            let mut best = 0;
            let mut source = None;
            for entry in data.as_array().into_iter().flatten() {
                let label = &entry["label"];
                let q = label
                    .as_u64()
                    .or_else(|| first(rx!(r"^([0-9]+)p"), label.as_str()?)?.parse().ok())
                    .unwrap_or_default();
                if let Some(src) = entry["file"].as_str()
                    && q > best
                    && !src.is_empty()
                    && !rx!(r"\.(m3u8|mpd)\b").is_match(src)
                {
                    best = q;
                    source = Some(src);
                }
            }
            if let Some(src) = source {
                return self.target(src);
            }
        }
        if let Some((_, src)) = rx!(r#"(//[^"'\s]+/([0-9]+)\.mp4)"#)
            .captures_iter(&text)
            .filter_map(|c| Some((c.get(2)?.as_str().parse::<u64>().ok()?, c.get(1)?.as_str())))
            .max_by_key(|(q, _)| *q)
        {
            return self.target(src);
        }
        if rx!(r"\.(m3u8|mpd)\b").is_match(&text) {
            return Err(Error::Unsupported);
        }
        self.blocked(Error::Protocol)
    }
    fn fux(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let title = first(
            rx!(r#"property\s*=\s*"og:title"\s*content\s*=\s*"([^"|]+)"#),
            s,
        )
        .or_else(|| first(rx!(r"/videos?/[0-9]+/([a-z0-9_-]+)"), s))
        .unwrap_or(&self.link.fid)
        .trim()
        .to_owned();
        let mut source = first(rx!(r"window\.INITIALSTATE\s*=\s*'([^']+)'"), s)
            .and_then(|v| files::base64(v).ok())
            .map_or_else(|| s.to_owned(), |v| decode(&v));
        let id = rx!(r#"(?:"mediaId"\s*:\s*|embedPlayer\(|data-id="|\}\)\()([0-9]+)"#);
        if !id.is_match(&source)
            && let Some(js) = first(rx!(r"(/js/player/(?:embed|web)/[0-9]+(?:\.js)?)"), s)
        {
            source = self.page(self.target(js)?.ok_or(Error::Protocol)?)?.1;
        }
        let offline = s.contains("This video is no longer available");
        let error = if offline {
            Error::NotFound
        } else {
            Error::Protocol
        };
        let media = first(id, &source)
            .or_else(|| first(id, s))
            .or_else(|| first(rx!(r"\(([0-9]+),\s*[0-9]+,\s*\["), &source))
            .ok_or(error)?;
        let qualities = first(rx!(r"\([0-9]+\s*,\s*[0-9]+\s*,\s*\[([0-9,]+)\]\);"), s)
            .unwrap_or("1080+720+480+360+240")
            .replace(',', "+");
        let url = Url::parse(&format!(
            "https://token.{}/{media}/desktop/{qualities}",
            self.link.site
        ))
        .map_err(|_| Error::Protocol)?;
        let mut h = HeaderMap::new();
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://www.fux.com"),
        );
        h.insert(
            header::ACCEPT,
            HeaderValue::from_static("application/json, text/javascript, */*; q=0.01"),
        );
        let reply = self.request(url, Some(String::new()), h)?.1;
        let data = json(&reply)?;
        let mut failure = error;
        let mut seen = std::collections::HashSet::new();
        let tokens = ["1080", "720", "480", "360", "240"]
            .into_iter()
            .map(|q| &data[q])
            .filter(|v| v["status"] == "success")
            .filter_map(|v| v["token"].as_str())
            .chain(first(rx!(r#""token"\s*:\s*"([^"]+)"#), &reply));
        for src in tokens.filter(|v| seen.insert(*v)) {
            match self.probe_token(src, &title) {
                Ok(url) => return Ok(Some(url)),
                Err(e @ (Error::Cancelled | Error::RateLimited(_))) => return Err(e),
                Err(e) => failure = e,
            }
        }
        Err(failure)
    }
    fn probe_token(&mut self, src: &str, title: &str) -> Result<Url, Error> {
        let media = self.target(src)?.ok_or(Error::Protocol)?;
        let file = File {
            info: self.info.clone(),
            media,
            referer: self.link.url.clone(),
            post: None,
            cookies: self.cookies.clone(),
            cancel: self.cancel.clone(),
        };
        let response = file.download(self.api, &HeaderMap::new())?;
        self.info.size = length(&response);
        let ext = if src.contains(".m4v") {
            "m4v"
        } else if src.contains(".mp4") {
            "mp4"
        } else {
            "flv"
        };
        self.info.name = format!("{title}.{ext}");
        Ok(file.media)
    }
}
