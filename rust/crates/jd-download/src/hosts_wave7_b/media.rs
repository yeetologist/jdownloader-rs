use super::{Error, Url, Value, Visit, first, pages, rx};

impl Visit<'_> {
    pub(super) fn soundclick(&mut self, h: &str) -> Result<Option<Url>, Error> {
        let id = self.link.fid.clone();
        if !self.link.url.as_str().contains(&id) {
            return Err(Error::NotFound);
        }
        let name = first(rx!(r#"id="sclkArtist_songInfo_title"[^>]*>([^<]+)"#), h).unwrap_or(&id);
        self.info.name = format!("{}.mp3", name.trim());
        let meta = rx!(
            r#"class="songinfo_metaBlock_labels"[^>]*>MP3</div>\s*<div>[^<]*?MP3 ([\d.]+ [a-z]+)"#
        );
        self.info.size = pages::bytes(first(meta, h));
        if !self.download {
            return Ok(None);
        }
        self.link.url = Url::parse(&format!(
            "https://www.soundclick.com/utils_download/download_song.cfm?ID={id}"
        ))
        .map_err(|_| Error::Protocol)?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        self.fallback = self.target(&format!(
            "/playerV5/panels/audioStream.cfm?songID={id}&r=0.{now}"
        ))?;
        self.target(&format!(
            "/utils_download/download_songDeliver.cfm?songID={id}&ppID=0&selectLevel=160"
        ))
    }
    pub(super) fn dj(&mut self, mut h: String) -> Result<Option<Url>, Error> {
        if let Some(c) = self.cookies.header_for(&self.link.url)
            && let Ok(raw) = c.to_str()
            && let Some(r) =
                first(rx!(r"(?:^|;\s*)secret=(\d+)"), raw).and_then(|v| v.parse::<i64>().ok())
            && let Some(t) = first(rx!(r"(?:^|;\s*)token=([^;]+)"), raw)
        {
            self.cookies
                .set_domain("72dj.com", "r", &(r - 100).to_string());
            self.cookies.set_domain("72dj.com", "t", t);
            h = self.page(self.link.url.clone())?;
        }
        let name = first(rx!(r#"var p_n="([^"]+)"#), &h)
            .or_else(|| first(rx!(r"<title>(?:下载湛江Dj小帅-)?([^<]+)"), &h))
            .unwrap_or(&self.link.fid);
        self.info.name = format!(
            "{}.mp3",
            name.trim().trim_end_matches(" - 72DJ舞曲网 www.72dj.com")
        );
        if !self.download {
            return Ok(None);
        }
        let down = self.follow(&format!("/down/{}.htm", self.link.fid))?;
        if let Some(src) = first(rx!(r#""(https?://[^"]*?down_mp3[^"]*)""#), &down) {
            return self.target(src);
        }
        if let Some(file) = first(rx!(r#"var thunder_url=\s*""\+durl\+"([^"]+)""#), &down) {
            self.cookies.set_domain("72dj.com", "uuauth", "ok");
            let auth = self.follow("https://data.72dj.com/getuuauthcode/")?;
            let code = first(rx!(r#"UUAuthCode="([^"]+)""#), &auth)
                .map(|s| format!("?{s}"))
                .unwrap_or_default();
            return self.target(&format!("https://data.72dj.com/mp3/{file}{code}"));
        }
        let path = first(rx!(r#"danceFilePath="([^"]+)""#), &h).ok_or(Error::AccountRequired)?;
        self.target(&format!(
            "https://mp372dj.lianzhixiu.com:37373/m4adj/{path}.m4a"
        ))
    }
    pub(super) fn rufox(&mut self, h: &str) -> Result<Option<Url>, Error> {
        let raw = if self.link.url.path() == "/" {
            if !rx!(r#"class="fileName""#).is_match(h) {
                return Err(Error::NotFound);
            }
            self.info.name = first(rx!(r#"<h2 class="fileName">([^<]+)"#), h)
                .or_else(|| first(rx!(r"<title>Файлы :: скачать ([^<]+) - RuFox"), h))
                .unwrap_or(&self.link.fid)
                .to_owned();
            first(rx!(r#"class="info">\s*<td>&nbsp;</td>\s*<td>([^<]+)"#), h)
        } else {
            self.info.name = format!(
                "{}.mp4",
                first(rx!(r#"itemprop="name">([^<]+)"#), h)
                    .unwrap_or(&self.link.fid)
                    .trim()
            );
            first(rx!(r#"class="size_video">([^<]+)"#), h)
        };
        self.info.size = pages::bytes(raw);
        if !self.download {
            return Ok(None);
        }
        if self.link.url.path() == "/" {
            let path = first(rx!(r#""(/download/[a-z0-9]{32})""#), h).ok_or(Error::Protocol)?;
            return self.target(&format!("https://files.rufox.ru{path}"));
        }
        let src = first(rx!(r#""(https?://videos?\.rufox\.ru/code/[^"]+)""#), h)
            .ok_or(Error::Protocol)?;
        let code = self.follow(src)?;
        let id = first(rx!(r"video_([a-z0-9]+)"), &code).ok_or(Error::Protocol)?;
        self.target(&format!("https://videos.rufox.ru/video/video_{id}.mp4"))
    }
    pub(super) fn alpha(&mut self, h: &str) -> Result<Option<Url>, Error> {
        let name = first(rx!(r#"id\s*=\s*"currentVideoTitle"\s*>\s*([^<]+)"#), h)
            .or_else(|| first(rx!(r#"/([^/"<>]+)\.mp4"#), h))
            .unwrap_or(&self.link.fid);
        let date = first(rx!(r"/([0-9]{8})_[^/]+\.mp4"), h)
            .and_then(|s| chrono::NaiveDate::parse_from_str(s, "%Y%m%d").ok())
            .map(|d| format!("{d}_"))
            .unwrap_or_default();
        self.info.name = format!("{date}alphatv_{}.mp4", name.trim());
        if !self.download {
            return Ok(None);
        }
        let doc = scraper::Html::parse_fragment(h);
        let selector = scraper::Selector::parse("#currentvideourl").map_err(|_| Error::Protocol)?;
        let player = doc.select(&selector).next().ok_or(Error::Protocol)?;
        if let Some(src) = player.attr("data-url") {
            return self.target(src);
        }
        let raw = player
            .attr("data-plugin-kplayer")
            .or_else(|| player.attr("data-plugin-player"))
            .ok_or(Error::Protocol)?;
        let json: Value = serde_json::from_str(raw).map_err(|_| Error::Protocol)?;
        self.target(json["url"].as_str().ok_or(Error::Protocol)?)
    }
    pub(super) fn mix(&mut self, h: &str) -> Result<Option<Url>, Error> {
        let id = first(rx!(r#"id="pl_track(\d+)""#), h)
            .or_else(|| first(rx!(r"p\.playTrackId(?:Part)?\((\d+)"), h))
            .or_else(|| first(rx!(r"var page_id = '(\d+)'"), h))
            .ok_or(Error::Protocol)?;
        let text = self.follow(&format!("https://mixupload.org/player/getTrackInfo/{id}"))?;
        let json: Value = serde_json::from_str(&text).map_err(|_| Error::Protocol)?;
        let track = match json.as_array() {
            Some(items) => items.first().ok_or(Error::NotFound)?,
            None => &json,
        };
        let artist = track["artist"].as_str().ok_or(Error::Protocol)?;
        let title = track["title"].as_str().ok_or(Error::Protocol)?;
        self.info.name = format!("{artist} - {title}.mp3");
        self.target(&format!(
            "https://mixupload.org/player/play/{id}/0/track.mp3"
        ))
    }
}
