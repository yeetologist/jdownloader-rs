use super::{
    Crawler, Entry, Error, HashSet, Page, Result, Url, Value, decode, extract_href_urls,
    extract_plaintext_urls, field, first, join, json, leaf, now, number, on_domain,
    referer_headers, required, rows, rx, title, url, url_name, values,
};
use base64::{Engine, engine::general_purpose::STANDARD};

impl Crawler<'_> {
    pub(super) fn hypem(&mut self, p: &Page) -> Result<()> {
        let data = json(required(
            rx!(r#"id=["']displayList-data["']>\s*(.*?)</script"#),
            &p.body,
        )?)?;
        let track = &data["tracks"][0];
        let name = format!(
            "{} - {}.mp3",
            field(&track["artist"])?,
            field(&track["song"])?
        );
        let source = url(&format!(
            "https://hypem.com/serve/source/{}/{}?_={}",
            leaf(&p.url),
            field(&track["key"])?,
            now()
        ))?;
        let data = self.data(&source)?;
        let link = url(field(&data["url"]).map_err(|_| Error::NotFound)?)?;
        let named = !link
            .host_str()
            .is_some_and(|h| on_domain(h, "soundcloud.com"));
        self.push(Entry::new(link).with_name(named.then_some(name)));
        Ok(())
    }
    pub(super) fn hq(&mut self, p: &Page) -> Result<()> {
        let b = &p.body;
        if p.url.path() == "/"
            || rx!(r"404 Not Found|<h1>Not Found|was not found on this server").is_match(b)
        {
            return Err(Error::NotFound);
        }
        let name = first(rx!(r"<title>(.*?) \| HQ Mature Tube"), b)
            .or_else(|| first(rx!(r"<h2[^>]*>(.*?)</h2>"), b))
            .map(decode);
        if let Some(raw) = first(
            rx!(r#"flashvars=["']file=(http://stream\.mywifesmom\.com/flv/\d+\.flv)&"#),
            b,
        ) {
            self.push(Entry::new(url(raw)?).with_name(name.map(|s| format!("{s}.flv"))));
            return Ok(());
        }
        if let Some(id) = first(rx!(r"value=.id_video=(\d+)"), b) {
            return self.add(&format!("http://www.xvideos.com/video{id}/"));
        }
        if b.contains("embedding_feed.php") || b.contains("flashvars=") {
            return Err(Error::Unsupported);
        }
        Err(Error::Empty)
    }
    pub(super) fn ign(&mut self, p: &Page) -> Result<()> {
        let b = &p.body;
        let name = first(rx!(r#"data-video-title="([^"]+)""#), b)
            .map_or_else(|| leaf(&p.url).to_owned(), decode);
        self.title = Some(name.clone());
        for raw in values(
            rx!(r#"<script[^>]+application/ld\+json[^>]*>(.*?)</script>"#),
            b,
        ) {
            if let Ok(data) = json(raw)
                && let Some(video) = video_object(&data)
            {
                if let Ok(raw) = field(&video["contentUrl"]) {
                    let file = video["name"].as_str().unwrap_or(&name);
                    self.push(Entry::new(url(raw)?).with_name(Some(format!("{file}.mp4"))));
                    return Ok(());
                }
                return self.add(field(&video["embedUrl"])?);
            }
        }
        if let Some(raw) = first(rx!(r#"id=["']__NEXT_DATA__["'][^>]*>(.*?)</script>"#), b) {
            let data = json(raw)?;
            let video = &data["props"]["pageProps"]["video"];
            if video.is_null() {
                return Err(Error::NotFound);
            }
            for item in rows(&video["assets"]) {
                if let (Some(raw), Some(h)) = (item["url"].as_str(), number(&item["height"])) {
                    self.push(Entry::new(url(raw)?).with_name(Some(format!("{name}_{h}.mp4"))));
                }
                if self.full() {
                    break;
                }
            }
            return Ok(());
        }
        if !rx!(r"^/videos/\d{4}/").is_match(p.url.path()) {
            return Err(Error::Protocol);
        }
        let legacy_title =
            rx!(r#"(?:hdr-video-title">|disqus_title="|<title>)([^"<]+?)(?:</h1>|";| Video - )"#);
        let name = first(rx!(r#"og:title" content="(.*?) - IGN""#), b)
            .or_else(|| first(legacy_title, b))
            .map(decode)
            .unwrap_or(name);
        self.title = Some(name.clone());
        let config = if let Some(raw) = first(rx!(r#""config_episodic":"([^"]+)"#), b) {
            let mut target = url(&raw.replace("\\/", "/"))?;
            target.set_scheme("https").map_err(|()| Error::Protocol)?;
            self.get(&target)?.body
        } else {
            b.clone()
        };
        let preferred = rx!(r#"(?:<downloadable|mime-type="video/mp4")\s+src="(https?://[^"]+)""#);
        let re = if preferred.is_match(&config) {
            preferred
        } else {
            rx!(r#""(https?://[^"]+\.mp4)"#)
        };
        for raw in values(re, &config) {
            let filename = if preferred.is_match(&config) {
                format!("{name}.mp4")
            } else {
                format!("{name}_ {}.mp4", self.items.len() + 1)
            };
            self.push(Entry::new(url(raw)?).with_name(Some(filename)));
            if self.full() {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn imcontent(&mut self, u: &Url) -> Result<()> {
        let headers = referer_headers(&url("https://fbjav.com/")?);
        let p = self.request(u, &headers, None, true)?;
        let key = first(rx!(r#"code\s*=\s*['"]([a-z0-9]{4,})"#), &p.body)
            .ok_or(Error::Unsupported)?
            .chars()
            .rev()
            .collect::<String>();
        let data = json(
            &self
                .request(
                    &url("https://player.imcontent.me/v2/getVideo")?,
                    &headers,
                    Some(format!("key={key}&sv=")),
                    false,
                )?
                .body,
        )?;
        if data.get("error").is_some() && data["data"].is_null() {
            return Err(Error::NotFound);
        }
        self.title = data["jid"].as_str().map(|s| s.replace('-', " "));
        let raw = STANDARD
            .decode(field(&data["data"])?)
            .map_err(|_| Error::Protocol)?;
        let text = String::from_utf8(raw)
            .map_err(|_| Error::Protocol)?
            .chars()
            .filter_map(|v| char::from_u32(u32::from(v) ^ u32::from(b'2')))
            .collect::<String>();
        self.add(field(&json(&text)?["url"])?)
    }
    pub(super) fn javcl(&mut self, p: &Page) -> Result<()> {
        let id = required(
            rx!(r#"id=["']?videoPlayer["']?[^>]*data-id=["']?(\d+)"#),
            &p.body,
        )?;
        let key = STANDARD.encode(format!("{id}RUR3JyscVV0ABVJYBQYAAigAW1sqBBxhA213Ak5SBnQ="));
        let name = first(rx!(r"<h1[^>]*>\s*([^<]+?)\s*</h1>"), &p.body).map(decode);
        let links = values(
            rx!(r#"<button[^>]*value=["']?([a-z0-9/+=]{16,})["']?[^>]*player-ep"#),
            &p.body,
        )
        .collect::<Vec<_>>();
        if links.is_empty() {
            return Err(Error::NotFound);
        }
        for (i, raw) in links.iter().enumerate() {
            let data = STANDARD.decode(raw).map_err(|_| Error::Protocol)?;
            let text = data
                .into_iter()
                .zip(key.bytes().rev().cycle())
                .map(|(a, b)| char::from(a ^ b))
                .collect::<String>();
            let suffix = u32::try_from(i)
                .ok()
                .and_then(|n| n.checked_add(97))
                .and_then(char::from_u32)
                .ok_or(Error::Protocol)?;
            let file = name.as_ref().map(|s| {
                if links.len() > 1 {
                    format!("{s}_{suffix}")
                } else {
                    s.clone()
                }
            });
            self.push(
                Entry::new(url(&text)?)
                    .with_name(file)
                    .with_referer(Some(p.url.clone())),
            );
            if self.full() {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn javfree(&mut self, p: &Page) -> Result<()> {
        let id = required(rx!(r#"player#([a-f0-9]+)["']"#), &p.body)?;
        self.title = leaf(&p.url).strip_suffix(".html").map(str::to_owned);
        let stream = self.get(&join(&p.url, &format!("/stream/{id}"))?)?;
        for link in extract_href_urls(&stream.body, &stream.url)
            .into_iter()
            .chain(extract_plaintext_urls(&stream.body, None))
        {
            self.push(Entry::new(link));
            if self.full() {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn javhd(&mut self, p: &Page) -> Result<()> {
        let name = title(&p.body).unwrap_or_else(|| p.url.path().to_owned());
        self.title = Some(name.clone());
        if let Some(raw) = first(rx!(r#":images="([^"]+)""#), &p.body) {
            let images = super::attribute_json(raw)?;
            for item in rows(&images) {
                let link = join(&p.url, field(&item["src"])?)?;
                let file = url_name(leaf(&link))
                    .map_or_else(|| format!("{name}.jpg"), |s| format!("{name}_{s}"));
                self.push(Entry::new(link).with_name(Some(file)));
                if self.full() {
                    return Ok(());
                }
            }
        }
        self.push(Entry::new(p.url.clone()));
        Ok(())
    }
    pub(super) fn today(&mut self, p: &Page) -> Result<()> {
        if rx!(r"404 Not Found\s*<|Page not found").is_match(&p.body) {
            return Err(Error::NotFound);
        }
        self.title = Some(leaf(&p.url).replace('-', " "));
        self.embeds(p)?;
        let mut seen = HashSet::new();
        for path in values(rx!(r"(/[\w-]+/\?link=\d+)"), &p.body)
            .filter(|s| seen.insert(*s))
            .take(self.options.max_pages - 1)
        {
            if self.full() {
                break;
            }
            let mirror = self.get(&join(&p.url, path)?)?;
            self.embeds(&mirror)?;
        }
        Ok(())
    }
    fn embeds(&mut self, p: &Page) -> Result<()> {
        let iframe = first(
            rx!(r#"<iframe id="main-player" src="(https?://player\.[^/]+/\d+/?)""#),
            &p.body,
        )
        .map(url)
        .transpose()?;
        let nested = if let Some(u) = iframe {
            if !u.host_str().is_some_and(|h| self.allowed(h)) {
                self.push(Entry::new(u));
                return Ok(());
            }
            Some(self.get(&u)?)
        } else {
            None
        };
        let page = nested.as_ref().unwrap_or(p);
        let mut found = false;
        for raw in values(
            rx!(r#"(?:playEmbed|window\.open)\(['"](https?://[^'"<>]+)"#),
            &page.body,
        ) {
            self.add(raw)?;
            found = true;
            if self.full() {
                return Ok(());
            }
        }
        if !found {
            for raw in values(rx!(r#"<iframe[^>]*?src=["']([^"']+)["']"#), &page.body) {
                self.push(Entry::new(join(&page.url, &raw.replace("\\/", "/"))?));
                if self.full() {
                    break;
                }
            }
        }
        Ok(())
    }
}

fn video_object(data: &Value) -> Option<&Value> {
    if data["@type"] == "VideoObject" {
        Some(data)
    } else {
        rows(data)
            .chain(rows(&data["@graph"]))
            .find(|v| v["@type"] == "VideoObject")
    }
}

impl Crawler<'_> {
    pub(super) fn iwara(&mut self, u: &Url) -> Result<()> {
        let api = url("https://apiq.iwara.tv")?;
        let endpoint = if let Some(slug) = first(rx!(r"^/(?:users|profile)/([^/]+)"), u.path()) {
            let profile = self.data(&join(&api, &format!("/profile/{slug}"))?)?;
            let user = &profile["user"];
            self.title = Some(field(&user["name"])?.to_owned());
            let mut base = join(&api, "/videos?sort=date")?;
            base.query_pairs_mut()
                .append_pair("user", field(&user["id"])?);
            base
        } else if u.path().starts_with("/playlist/") {
            join(&api, u.path())?
        } else {
            let id = leaf(u);
            let data = self.data(&join(&api, &format!("/video/{id}"))?)?;
            self.title = data["title"].as_str().map(str::to_owned);
            return self.video(&data, id, u.clone());
        };
        let mut seen = HashSet::new();
        for page in 0..self.options.max_pages {
            let mut target = endpoint.clone();
            target
                .query_pairs_mut()
                .append_pair("page", &page.to_string());
            let data = self.data(&target)?;
            if self.title.is_none() {
                self.title = data["playlist"]["title"].as_str().map(str::to_owned);
            }
            let before = seen.len();
            for item in rows(&data["results"]) {
                let id = field(&item["id"])?;
                if id == "thumbnails" || !seen.insert(id.to_owned()) {
                    continue;
                }
                self.video(item, id, url(&format!("https://iwara.tv/video/{id}"))?)?;
                if self.full() {
                    return Ok(());
                }
            }
            if seen.len() == before
                || number(&data["count"])
                    .zip(number(&data["limit"]))
                    .is_none_or(|(count, limit)| count < limit)
            {
                break;
            }
        }
        Ok(())
    }
    fn video(&mut self, data: &Value, id: &str, link: Url) -> Result<()> {
        if let Ok(raw) = field(&data["embedUrl"]) {
            return self.add(raw);
        }
        if data["private"] == true || data["message"] == "errors.privateVideo" {
            return Err(Error::AccountRequired);
        }
        let author = data["user"]["name"].as_str();
        let created = data["createdAt"].as_str().and_then(|s| s.get(..10));
        let name = match (created, author, data["title"].as_str()) {
            (Some(d), Some(a), Some(t)) => format!("{d}_{a} {t}.mp4"),
            (_, Some(a), Some(t)) => format!("{a}_{id}_{t}.mp4"),
            (_, _, Some(t)) => format!("{id}_{t}.mp4"),
            _ => format!("{id}.mp4"),
        };
        self.push(Entry::new(link).with_name(Some(name)));
        Ok(())
    }
}
