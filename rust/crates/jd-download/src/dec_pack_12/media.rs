use super::{
    Crawler, Entry, Error, HashSet, Result, Url, Value, decode, extract_href_urls,
    extract_plaintext_urls, family, field, first, is_container, join, json, leaf, required, rx,
    url, values,
};
impl Crawler<'_> {
    pub(super) fn auction(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        let b = &p.body;
        self.title = first(rx!("<title[^>]*>\\s*([^<]+)"), b)
            .or_else(|| first(rx!(r#"class=["']lot-name["'][^>]*>([^<]+)"#), b))
            .map(decode);
        for re in [
            rx!(
                r#"class\s*=\s*["']carousel-item modal-trigger["'][^>]*background-image:\s*url\(['"]([^'"]+)"#
            ),
            rx!(
                r#"<li[^>]*class\s*=\s*["'][^"']*(?:image-slide|products-gallery)[^>]*>\s*<a[^>]*href\s*=\s*["']([^"']+)"#
            ),
        ] {
            for raw in values(re, b) {
                let link = join(&p.url, raw)?;
                self.add(&rx!(r"-\d+(\.\w+)$").replace_all(link.as_str(), "$1"))?;
            }
        }
        Ok(())
    }
    pub(super) fn gallery(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        let b = &p.body;
        if !is_container(&p.url) || rx!(r">\s*No such post|This room does not exist").is_match(b) {
            return Err(Error::NotFound);
        }
        let title = first(rx!(r#"class=["']gallery_name["'][^>]*>\s*<h1>([^<]+)"#), b);
        let owner = first(
            rx!(
                r#"Room Owner\s*:\s*</h1>\s*<p class=["']post_details post_detls_inline["']>([^<]+)"#
            ),
            b,
        );
        self.title = Some(match (owner, title) {
            (Some(owner), Some(t)) => format!("{} - {}", decode(owner.trim()), decode(t.trim())),
            (_, Some(t)) => decode(t),
            _ => first(rx!(r#"id=["']galry_detl_id["'][^>]*value=["'](\d+)"#), b)
                .map_or_else(|| leaf(u).replace('-', " "), str::to_owned),
        });
        for re in [
            rx!(r#"["'](https?://[^/"']+/public/media/front/post/img/\d+[^<>"']+)["']"#),
            rx!(r#"["'](https?://[^/"']+/storage/app/[^<>"']+\.mp4)["']"#),
        ] {
            for raw in values(re, b) {
                self.add(raw)?;
            }
        }
        Ok(())
    }
    pub(super) fn images(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        for raw in values(
            rx!(
                r#"((?:https?:)?//[^/"'\s]*reactor\.cc/pics/post/full/[^"'<>\s]+?\.(?:jpe?g|png|gif))"#
            ),
            &p.body,
        ) {
            let target = join(&p.url, raw)?;
            if target.host_str().and_then(family) == Some(self.site) {
                self.push(Entry::new(target));
            }
        }
        let blocked = rx!(
            "Небезопасный контент - только для зарегистрированных пользователей|joyreactor.cc/images/unsafe_ru.gif"
        );
        if self.items.is_empty() && blocked.is_match(&p.body) {
            return Err(Error::NotFound);
        }
        Ok(())
    }
    pub(super) fn embeds(&mut self, u: &Url) -> Result<()> {
        let p = self.get(&url(&format!("{u}/watching.html"))?)?;
        for link in extract_href_urls(&p.body, &p.url)
            .into_iter()
            .chain(extract_plaintext_urls(&p.body, None))
        {
            let embed = rx!(
                r"^https?://(?:www\.)?(?:draplay\.info|asianbxkiun\.pro|gogoplay[145]\.com|goload\.pro|asianwatch\.net|dembed1\.com|membed1?\.net|asianplay\.(?:net|pro)|gogohd\.net|anihdplay\.com|goone\.pro|embtaku\.pro|s3taku\.com|asianload\.net|asianembed\.io|k-vid\.net|asianhdplay\.(?:net|pro)|asianhd1\.com)/(?:(?:download|embedplus|(?:play|streaming)\.php)\?id=[^/]+|videos/[\w-]+)$"
            );
            if embed.is_match(link.as_str()) {
                self.push(Entry::new(link));
            }
        }
        Ok(())
    }
    pub(super) fn music(&mut self, u: &Url) -> Result<()> {
        let b = self.get(u)?.body;
        if u.path().starts_with("/track/") {
            return self.track(&b, None);
        }
        let artist = first(rx!(r#"class=["']al_artist["']>\s*<a[^>]*>([^<]+)"#), &b);
        let title = first(rx!(r#"data-load=["']album/[a-z0-9]+["'][^>]*>([^<]+)"#), &b);
        self.title = artist
            .zip(title)
            .map(|(a, t)| format!("{} - {}", decode(a.trim()), decode(t.trim())));
        let mut seen = HashSet::new();
        let ids: Vec<_> = values(rx!(r#"playSong\(['"]([a-z0-9]+)['"]\)"#), &b)
            .filter(|id| seen.insert(*id))
            .collect();
        let width = ids.len().to_string().len();
        for (i, id) in ids.into_iter().enumerate() {
            if self.full() {
                break;
            }
            let p = self.get(&url(&format!("https://rappers.in/track/{id}"))?)?;
            self.track(&p.body, Some(&format!("{:0width$}.", i + 1)))?;
        }
        Ok(())
    }
    fn track(&mut self, b: &str, prefix: Option<&str>) -> Result<()> {
        let (tracks, key) = if let Some(raw) = first(rx!(r"var songsObject\s*=\s*(\[.*?\])\s*;"), b)
        {
            (json(raw)?, "url")
        } else {
            let raw = required(
                rx!(r#"type=["']application/ld\+json["'][^>]*>\s*(\{.*?\})\s*</script>"#),
                b,
            )?;
            (Value::Array(vec![json(raw)?]), "contentUrl")
        };
        let rows = tracks.as_array().ok_or(Error::Protocol)?;
        for t in rows {
            let mut name = decode(field(&t["name"])?.trim());
            if key == "url" || !name.to_lowercase().ends_with(".mp3") {
                name.push_str(".mp3");
            }
            if rows.len() == 1
                && let Some(s) = prefix
            {
                name.insert_str(0, s);
            }
            self.push(Entry::new(url(field(&t[key])?)?).with_name(Some(name)));
        }
        Ok(())
    }
    pub(super) fn songs(&mut self, u: &Url) -> Result<()> {
        let b = self.get(u)?.body;
        self.title = first(rx!(r"^/([^/]+)/songs"), u.path()).map(decode);
        let data = json(required(rx!(r"var config\s*=\s*(\{.*?\})\s*;"), &b)?)?;
        for song in data["SONGS_WITH_PAGINATION"]["results"]
            .as_array()
            .ok_or(Error::Protocol)?
        {
            let name = field(&song["artist"]["name"])
                .ok()
                .zip(song["name"].as_str())
                .map(|(a, t)| format!("{a}{t}.mp3"));
            let bytes = song["duration"]
                .as_u64()
                .and_then(|v| v.checked_mul(song["bitrate"].as_u64()?))
                .and_then(|v| v.checked_mul(128));
            self.push(
                Entry::new(join(u, field(&song["homepage_url"])?)?)
                    .with_size(bytes)
                    .with_name(name),
            );
        }
        Ok(())
    }
    pub(super) fn bull(&mut self, u: &Url) -> Result<()> {
        let episode = u.path().contains("/episodes/");
        let kind = if episode { "episode-videos" } else { "films" };
        let lookup = url(&format!(
            "https://www.redbull.com/v3/api/graphql/v1/v3/feed/de-DE%3Ede-INT?filter[type]={kind}&filter[uriSlug]={}&disableUsageRestrictions=true&rb3Schema=v1:urlLookup&rb3CountryCode=de",
            leaf(u)
        ))?;
        let data = json(&self.get(&lookup)?.body)?;
        let id = field(&data["data"]["translations"][0]["id"]).map_err(|_| Error::NotFound)?;
        let id: String = url::form_urlencoded::byte_serialize(id.as_bytes()).collect();
        let path = if episode {
            format!("episodewithplaylist?videoId={id}")
        } else {
            format!(
                "vodwithplaylist?videoId={id}&scoring=featuredFresh&disableUsageRestrictions=false&playlistItems=20&localeMixing=de-DE%3Ede-INT&relatedTo={id}&spaces=redbull_com%2Crbtv%2Credbullmusic"
            )
        };
        let data = json(
            &self
                .get(&url(&format!(
                    "https://api-player.redbull.com/rbcom/{path}"
                ))?)?
                .body,
        )?;
        let mut title = field(&data["title"])?.to_owned();
        if let (Some(s), Some(e)) = (
            data["seasonNumber"].as_u64(),
            data["episodeNumber"].as_u64(),
        ) {
            use std::fmt::Write;
            write!(title, " - S{s:02}E{e:02}").map_err(|_| Error::Protocol)?;
        }
        if let Some(sub) = data["subHeading"].as_str() {
            title.push_str(" - ");
            title.push_str(sub);
        }
        let master = url(field(&data["videoUrl"])?)?;
        self.title = Some(title.clone());
        if !master.host_str().is_some_and(|h| self.allowed(h)) {
            self.push(Entry::new(master));
            return Ok(());
        }
        let playlist = self.get(&master)?;
        if !playlist.body.trim_start().starts_with("#EXTM3U") {
            return Err(Error::Protocol);
        }
        let mut variant = None;
        for line in playlist.body.lines().map(str::trim) {
            if line.starts_with("#EXT-X-STREAM-INF:") {
                variant = Some(line);
            } else if !line.is_empty()
                && !line.starts_with('#')
                && let Some(tag) = variant.take()
            {
                let name = first(rx!(r"RESOLUTION=\d+x(\d+)"), tag)
                    .map(|height| format!("{title}_{height}p.mp4"));
                self.push(Entry::new(join(&playlist.url, line)?).with_name(name));
            }
        }
        if self.items.is_empty() && playlist.body.contains("#EXTINF:") {
            self.push(Entry::new(master).with_name(Some(format!("{title}.mp4"))));
        }
        Ok(())
    }
}
