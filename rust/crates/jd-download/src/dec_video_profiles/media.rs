use super::{Crawler, Error, Page, decode, first, join, leaf, rx};
use serde_json::Value;

impl Crawler<'_> {
    pub(super) fn extract(&mut self, page: &Page) -> Result<(), Error> {
        let body = &page.body;
        let root = self.root.clone();
        let p = root.path();
        match self.host {
            "pornhub.com"
                if p.starts_with("/embed")
                    || p.starts_with("/shorties/")
                    || root.query_pairs().any(|(k, _)| k == "viewkey") =>
            {
                self.sources(body);
                if self.items.is_empty()
                    && let Some(key) =
                        first(rx!(r"view_video\.php\?viewkey=((?:ph)?[a-f0-9]+)"), body)
                {
                    self.add(&format!("/view_video.php?viewkey={key}"), None);
                }
            }
            "pornhub.com" => self.hub(body),
            "xhamster.com" => self.hamster(body),
            "motherless.xxx" => self.motherless(body),
            "eporner.com" => self.eporner(body),
            "xvideos.com" => self.xvideo_links(body),
            "voe.sx" if p.starts_with("/folder/") => {
                for c in rx!(r#"/([a-z0-9]{12})["'](?:[^>]*>\s*<h6[^>]*>([^<]+)</h6>)?"#)
                    .captures_iter(body)
                {
                    let title = c.get(2).map_or(&c[1], |s| s.as_str());
                    self.add(
                        &format!("/{}", &c[1]),
                        Some(format!("{}.mp4", decode(title.trim_end_matches(".mp4")))),
                    );
                }
            }
            "filemoon.sx" | "voe.sx" => self.tracks(body),
            "missav.ws" => {
                self.add(&format!("/en/{}", leaf(&root)), None);
                let pattern = rx!(
                    r#"<a\s+href=["'](https?://[^"']+)["']\s+target=["']_blank["']\s+rel=["']nofollow noopener["']"#
                );
                for c in pattern.captures_iter(body) {
                    self.add(&c[1], None);
                }
            }
            "spankbang.com" if p.contains("/playlist/") => {
                let id = p
                    .split('/')
                    .nth(1)
                    .and_then(|v| v.split('-').next())
                    .ok_or(Error::Protocol)?;
                for c in
                    rx!(r#"["'](/([a-z0-9]+)-[a-z0-9]+/playlist/[^"']+)["']"#).captures_iter(body)
                {
                    if &c[2] == id {
                        self.add(&c[1], None);
                    }
                }
                if self.items.is_empty() {
                    self.sources(body);
                }
            }
            "spankbang.com" => self.spankbang(page)?,
            "playvids.com" | "pornflip.com" => self.sources(body),
            "porntrex.com" if p.starts_with("/albums/") => {
                for c in rx!(r#"href=["']([^"']+)["']\s+class=["']item["']\s+rel=["']images["']"#)
                    .captures_iter(body)
                {
                    self.add(&c[1], None);
                }
            }
            _ => {
                let pattern = if p.starts_with("/models/") {
                    rx!(r#"href\s*=\s*["']((?:https?://[^/]+)?/video/\d+/[^"']+)["']"#)
                } else {
                    rx!(r#"data-playlist-item\s*=\s*["']([^"']+)["']"#)
                };
                for c in pattern.captures_iter(body) {
                    let url = join(&page.url, &c[1])?;
                    let name = (self.host == "porntrex.com")
                        .then(|| format!("{}.mp4", leaf(&url).replace('-', " ")));
                    self.add(url.as_str(), name);
                }
            }
        }
        Ok(())
    }

    fn hub(&mut self, body: &str) {
        let root = self.root.clone();
        let path = root.path();
        if rx!("^/(?:model|pornstar)/[^/]+/?$").is_match(path) {
            let prefix = format!("{}/", path.trim_end_matches('/'));
            let pattern = rx!(
                r#"["'](/(?:model|pornstar)/[^/]+/(?:videos/upload|videos/trailers|videos|trailers|gifs))["']"#
            );
            for c in pattern.captures_iter(body) {
                if c[1].starts_with(&prefix) {
                    self.add(&c[1], None);
                }
            }
            if !self.items.is_empty() {
                return;
            }
        }
        if path.starts_with("/album/") {
            for c in rx!(r#"["']/photo/(\d+)["'](\s*>\s*<div[^>]*class=["']gifStamp["'])?"#)
                .captures_iter(body)
            {
                let ext = if c.get(2).is_some() { "mp4" } else { "jpg" };
                self.add(
                    &format!("/photo/{}", &c[1]),
                    Some(format!("{}.{ext}", &c[1])),
                );
            }
        } else if path.contains("/photos") {
            for c in rx!(r#"id=["']albumphoto(\d+)"#).captures_iter(body) {
                self.add(&format!("/album/{}", &c[1]), None);
            }
        } else if path.contains("/gifs") {
            for c in rx!(r#"/gif/(\d+)"#).captures_iter(body) {
                self.add(&c[0], Some(format!("{}.webm", &c[1])));
            }
        } else {
            let pattern = rx!(
                r#"(?:id=["'](?:videoPlaylist|showAllChanelVideos)|class=["']videoUList)(.*?)(?:</section>|</ul>)"#
            );
            let section = first(pattern, body).unwrap_or(body);
            for c in rx!(r#"(?:[_-]vkey\s*=\s*["']|view_video\.php\?viewkey=)([a-z0-9]+)"#)
                .captures_iter(section)
            {
                self.add(&format!("/view_video.php?viewkey={}", &c[1]), None);
            }
        }
    }

    fn hamster(&mut self, body: &str) {
        let path = self.root.path().to_owned();
        if path.starts_with("/photos/gallery/") {
            let total = first(rx!(r#""photosCount"\s*:\s*(\d+)"#), body);
            for c in rx!(r#"(?:["']imageURL["']\s*:|class=['"]slideImg['"]\s+src=)\s*["']([^"']+)"#)
                .captures_iter(body)
            {
                let raw = c[1].replace(r"\/", "/");
                let index = self.items.len() + 1;
                let ext = raw
                    .split('?')
                    .next()
                    .and_then(|v| v.rsplit_once('.'))
                    .map_or("jpg", |(_, s)| s);
                let name = total.map_or_else(
                    || format!("{index}.{ext}"),
                    |n| format!("{index:0width$}_{n}.{ext}", width = n.len()),
                );
                self.add(&raw, Some(name));
            }
            return;
        }
        if path.trim_end_matches('/').ends_with("/photos") {
            for c in rx!(r"/photos/gallery/[a-z0-9_-]+-\d+").find_iter(body) {
                self.add(c.as_str(), None);
            }
            return;
        }
        if let Some(json) = first(
            rx!(r"window\.initials\s*=\s*(\{.*?\})\s*;\s*</script>"),
            body,
        ) && let Ok(data) = serde_json::from_str::<Value>(json)
        {
            for key in [
                "/singlePlaylistComponent/playlist/list",
                "/momentsComponent/videoListProps/videoThumbProps",
                "/videoListComponent/videoThumbProps",
                "/pagesCategoryComponent/trendingVideoListProps/videoThumbProps",
                "/trendingVideoSectionComponent/videoListProps/videoThumbProps",
            ] {
                if let Some(videos) = data.pointer(key).and_then(Value::as_array) {
                    for video in videos {
                        if let Some(raw) = video["pageURL"].as_str() {
                            let name = video["title"].as_str().map(|t| format!("{t}.mp4"));
                            self.add(raw, name);
                        }
                    }
                    return;
                }
            }
        }
        let pattern = if path.contains("/shorts") || path.contains("/moments") {
            rx!(r#"/(?:shorts|moments)/[a-z0-9_-]+"#)
        } else {
            rx!(r#"/videos/[^<>"'\s]+"#)
        };
        for m in pattern.find_iter(body) {
            if !rx!(r"/videos/(?:[a-f0-9]{24}-watch-later|eu$|friends$)").is_match(m.as_str()) {
                self.add(m.as_str(), None);
            }
        }
    }

    fn motherless(&mut self, body: &str) {
        if self.root.path().starts_with("/g/") {
            for c in rx!(r#"/g[iv]/([\w%-]+)"#).captures_iter(body) {
                if &c[1] == leaf(&self.root) {
                    self.add(&c[0], None);
                }
            }
            return;
        }
        for c in rx!(r#"data-gallery-codename=["']([a-z0-9]+)"#).captures_iter(body) {
            self.add(&format!("/G{}", &c[1]), None);
        }
        let pattern = rx!(
            r#"<a\s+[^>]*href=["'](?:https?://[^/]+)?(?:/[^/"']+)*/([a-z0-9]+)["'][^>]*class=["']img-container["']"#
        );
        for c in pattern.captures_iter(body) {
            let name = first(rx!(r#"title=["']([^"']+)"#), &c[0]).map(decode);
            self.add(&format!("/{}", &c[1]), name);
        }
    }

    fn eporner(&mut self, body: &str) {
        let pattern = rx!(
            r#"href=["'](/photo/[a-z0-9]+/([\w-]+)/)["'](?:[^>]*>\s*<img[^>]+src=["']([^"']+))?"#
        );
        let width = pattern.captures_iter(body).count().to_string().len();
        for (i, c) in pattern.captures_iter(body).enumerate() {
            let ext = if c
                .get(3)
                .is_some_and(|s| rx!(r"\.gif$").is_match(s.as_str()))
            {
                "mp4"
            } else {
                "jpg"
            };
            self.add(&c[1], Some(format!("{:0width$}_{}.{ext}", i + 1, &c[2])));
        }
    }

    pub(super) fn xvideo_links(&mut self, body: &str) {
        for c in rx!(r#"["'](/video[^/"']+/[^<>"']+)"#).captures_iter(body) {
            self.add(&c[1], None);
        }
    }

    fn tracks(&mut self, body: &str) {
        self.add(self.root.clone().as_str(), None);
        let unpacked = if self.host == "filemoon.sx" {
            unpack_tracks(body)
        } else {
            None
        };
        let body = unpacked.as_deref().unwrap_or(body);
        let mut tracks = Vec::new();
        for m in rx!(r"<track\b[^>]*>|\{[^{}]*\.(?:vtt|srt)[^{}]*\}").find_iter(body) {
            let tag = m.as_str();
            if (!tag.contains("kind") || rx!("captions|subtitles").is_match(tag))
                && let Some(raw) = first(rx!(r#"(?:src|file)["']?\s*[:=]\s*["']([^"']+)"#), tag)
            {
                tracks.push(raw.replace(r"\/", "/"));
            }
        }
        for raw in &tracks {
            let name = self.package.as_deref().map(|t| {
                if tracks.len() == 1 {
                    format!("{t}.vtt")
                } else {
                    format!("{t}_{}", raw.rsplit('/').next().unwrap_or_default())
                }
            });
            self.add(raw, name);
        }
    }

    fn spankbang(&mut self, page: &Page) -> Result<(), Error> {
        self.sources(&page.body);
        if !self.items.is_empty() || self.done() {
            return Ok(());
        }
        let Some(key) = first(rx!(r#"data-streamkey\s*=\s*["']([^"']+)"#), &page.body) else {
            return Ok(());
        };
        let api = join(&page.url, "/api/videos/stream")?;
        let cookies = self.web.cookies().header_for(&api);
        let csrf = cookies
            .as_ref()
            .and_then(|header| header.to_str().ok())
            .and_then(|s| {
                s.split(';')
                    .find_map(|pair| pair.trim().strip_prefix("sb_csrf_session="))
            });
        let data = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("data", "0")
            .append_pair("id", key)
            .append_pair("sb_csrf_session", csrf.unwrap_or("null"))
            .finish();
        let mut headers = http::HeaderMap::new();
        if let Some(token) = csrf.and_then(|s| http::HeaderValue::from_str(s).ok()) {
            headers.insert("x-csrftoken", token);
        }
        let result = self.fetch_with(&api, super::Method::Post(data), headers)?;
        self.sources(&result.body);
        Ok(())
    }

    fn sources(&mut self, body: &str) {
        let text = body.replace(r"\/", "/");
        let quality = self
            .root
            .query_pairs()
            .find(|(k, _)| k == "quality")
            .map(|(_, v)| v.into_owned());
        let pattern = rx!(
            r#"(?:<source\b[^>]*?\bsrc|["'](?:videoUrl|file|src|(?:stream_url_)?(?:[0-9]+p|4k|m3u8))["']|data-(?:hls-)?src\d*|\d+p)\s*[:=]\s*\[?\s*["']([^"']+)["']"#
        );
        for c in pattern.captures_iter(&text) {
            if quality.as_ref().is_some_and(|q| !c[0].contains(q)) {
                continue;
            }
            if rx!(r"\.(?:mp4|m3u8|webm|mov)(?:[?#]|$)").is_match(&c[1])
                || c[0].starts_with("<source")
            {
                self.add(&c[1], None);
            }
        }
        for c in rx!(r#"video_vars(?:\[video_urls\])?\[\d+p\]=\s*(https?://[^&<>"'\s]+)"#)
            .captures_iter(&text)
        {
            self.add(&c[1], None);
        }
    }
}

fn unpack_tracks(body: &str) -> Option<String> {
    let script =
        rx!(r#"p\}\(\s*'((?:\\.|[^'\\])*)',\s*(\d+),\s*(\d+),\s*'([^']*)'\.split\('\|'\)"#);
    for c in script.captures_iter(body) {
        let radix = c[2].parse::<u32>().ok().filter(|n| (2..=36).contains(n))?;
        let count = c[3].parse::<usize>().ok()?.min(65536);
        let words: Vec<_> = c[4].split('|').take(count).collect();
        let packed = c[1].replace('\\', "");
        let mut text = String::new();
        let mut pos = 0;
        for token in rx!(r"\b[a-z0-9]+\b").find_iter(&packed) {
            let replacement = usize::from_str_radix(token.as_str(), radix)
                .ok()
                .and_then(|i| words.get(i))
                .copied()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| token.as_str());
            if text.len() + replacement.len() + token.start() - pos > 4 << 20 {
                return None;
            }
            text.push_str(&packed[pos..token.start()]);
            text.push_str(replacement);
            pos = token.end();
        }
        text.push_str(&packed[pos..]);
        if text.contains("tracks") {
            return Some(text);
        }
    }
    None
}
