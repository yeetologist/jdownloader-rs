use super::{
    Crawler, Entry, Error, Result, Url, aes, b64, decode, decoded, extension, field, first,
    is_container, join, json, leaf, links, og, query, required, rows, rx, title, url, values,
};
use sha2::{Digest, Sha256};

fn digest_prefix<const N: usize>(value: &str) -> [u8; N] {
    let hash = Sha256::digest(value.as_bytes());
    std::array::from_fn(|i| {
        let byte = hash[i / 2];
        let nibble = if i % 2 == 0 { byte >> 4 } else { byte & 15 };
        b"0123456789abcdef"[usize::from(nibble)]
    })
}
fn embed(stored: &str, secrets: &str) -> Result<String> {
    let (key, iv) = secrets.split_once('.').ok_or(Error::Protocol)?;
    let mut bytes = b64(&decoded(stored)?)?;
    aes::decrypt(
        &digest_prefix::<32>(key),
        &mut bytes,
        Some(digest_prefix(iv)),
    )?;
    let pad = *bytes.last().ok_or(Error::Protocol)?;
    if !(1..=16).contains(&pad) || !bytes.ends_with(&vec![pad; usize::from(pad)]) {
        return Err(Error::Protocol);
    }
    bytes.truncate(bytes.len() - usize::from(pad));
    String::from_utf8(bytes).map_err(|_| Error::Protocol)
}
fn clean(text: &str) -> String {
    let s = decode(text);
    let s = rx!(r"https?://\S+\s*").replace_all(&s, "");
    let s = rx!(r"(.+#\w+)\s*.+").replace_all(&s, "$1");
    rx!(r"WATCH FULL VIDEO.*|\s*on SexyPorn$")
        .replace_all(&s, "")
        .trim()
        .to_owned()
}
impl Crawler<'_> {
    pub(super) fn stream(&mut self, u: &Url) -> Result<()> {
        let root = url("https://stream-mdh.co/")?;
        self.get(&root)?;
        let p = if let Some(id) = first(rx!(r"^/view/.*?/(.+)"), &u[url::Position::BeforePath..]) {
            self.get(&join(&root, &format!("/embed/{id}"))?)?
        } else {
            let page = self.get(u)?;
            if !is_container(&page.url) {
                return Err(Error::NotFound);
            }
            page
        };
        if let (Some(stored), Some(secrets)) = (
            first(rx!(r"embedDecrypt\('([^']+)"), &p.body),
            first(rx!(r"var _evitem\s*=\s*'([^']+)'"), &p.body),
        ) {
            return self.add(&embed(stored, secrets)?);
        }
        let v = url(required(
            rx!(r#"iframe src\s*=\s*["'](https?://[^"']+)"#),
            &p.body,
        )?)?;
        let name =
            if !leaf(&v).contains('.') || rx!(r"\.(?:html?|mp4|webm|mkv)$").is_match(leaf(&v)) {
                title(&p.body)
            } else {
                None
            };
        self.push(Entry::new(v).with_name(name));
        Ok(())
    }
    pub(super) fn spiegel(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        if let Some(slug) = first(rx!(r"^/fotostrecke/([a-z0-9-]+)-\d+\.html$"), u.path()) {
            let name = slug.replace('-', " ");
            if rx!(r"\d+-\d+\.html$").is_match(p.url.path()) {
                let raw = required(rx!(r#"class="biga-image".*?<img src="([^"]+)"#), &p.body)?;
                self.push(Entry::new(url(raw)?).with_name(Some(format!("{name}.jpg"))));
            } else {
                let images = rx!(
                    r#"<img\s+data-image-el[^>]*class="[^"]*mx-auto[^"]*"[^>]*src\s*=\s*"([^"]+)"#
                );
                for (i, raw) in values(images, &p.body).enumerate() {
                    let v = url(raw)?;
                    let filename = format!("{name}-{}.{}", i + 1, extension(&v));
                    self.push(Entry::new(v).with_name(Some(filename)));
                }
                self.title = Some(name);
            }
            return Ok(());
        }
        let raw =
            first(rx!(r#"data-settings="([^"]+apiUrl[^"]+)""#), &p.body).ok_or(Error::Empty)?;
        let settings = json(&decode(&raw.replace("&quot;", "\"")))?;
        let base = field(&settings["apiUrl"])?;
        let id = field(&settings["mediaId"])?;
        let data = json(&self.get(&url(&format!("{base}/v2/media/{id}"))?)?.body)?;
        for video in rows(&data["playlist"]) {
            let name = field(&video["title"]).or_else(|_| field(&video["mediaid"]))?;
            let published = chrono::DateTime::from_timestamp(
                video["pubdate"].as_i64().ok_or(Error::Protocol)?,
                0,
            )
            .ok_or(Error::Protocol)?
            .format("%Y-%m-%d");
            for src in rows(&video["sources"]) {
                let label = src["label"]
                    .as_str()
                    .map_or_else(String::new, |s| format!("_{s}"));
                let file = format!("{published}_{name}{label}.mp4");
                self.push(
                    Entry::new(url(field(&src["file"])?)?)
                        .with_package(Some(name.to_owned()))
                        .with_name(Some(file)),
                );
            }
        }
        Ok(())
    }
    pub(super) fn ted(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        let s = &p.body;
        if u.path().starts_with("/playlists/") {
            for raw in values(rx!(r#"<a\s+href="([^"]+referrer=playlist[^"]*)""#), s) {
                self.push(Entry::new(join(&url("https://www.ted.com/")?, raw)?));
            }
            if !self.items.is_empty() {
                return Ok(());
            }
            let raw = first(
                rx!(r#"q\("permalink\.init",(\{.*?\})\s*\)?;?\s*</script>"#),
                s,
            )
            .or_else(|| {
                first(
                    rx!(r#"type="application/json">\s*(\{.*?\})\s*</script>"#),
                    s,
                )
            })
            .ok_or(Error::Protocol)?;
            let data = json(raw)?;
            let list = &data["props"]["pageProps"]["playlist"];
            self.title = list["title"].as_str().map(str::to_owned);
            for node in rows(&list["videos"]["nodes"]) {
                self.add(field(&node["canonicalUrl"])?)?;
            }
            return Ok(());
        }
        if let Some(raw) = first(
            rx!(r#"class="external" href="(https?://(?:www\.)?youtube\.com/[^"]+)"#),
            s,
        )
        .or_else(|| {
            first(
                rx!(r#"<iframe src="(https?://(?:www\.)?youtube\.com/embed/[\w-]+)"#),
                s,
            )
        }) {
            return self.add(raw);
        }
        let raw = first(
            rx!(r#"id="__NEXT_DATA__"[^>]*>\s*(\{.*?\})\s*</script>"#),
            s,
        )
        .ok_or(Error::NotFound)?;
        let data = json(raw)?;
        let video = &data["props"]["pageProps"]["videoData"];
        let parsed;
        let player = if video["videoPlayerData"].is_object() {
            &video["videoPlayerData"]
        } else {
            parsed = json(field(&video["playerData"])?)?;
            &parsed
        };
        let ext = &player["external"];
        if ext["service"]
            .as_str()
            .is_some_and(|v| v.eq_ignore_ascii_case("youtube"))
            && let Ok(code) = field(&ext["code"])
        {
            self.add(&format!("https://www.youtube.com/watch?v={code}"))?;
        }
        if let Ok(uri) = field(&ext["uri"]) {
            self.add(uri)?;
        }
        self.title = video["title"].as_str().map(str::to_owned);
        for row in rows(&player["resources"]["h264"]) {
            let rate = &row["bitrate"];
            let rate = rate
                .as_str()
                .map_or_else(|| rate.to_string(), str::to_owned);
            let name = self.title.as_ref().map(|t| format!("{t}_{rate}.mp4"));
            self.push(
                Entry::new(url(field(&row["file"])?)?)
                    .with_name(name)
                    .with_referer(Some(p.url.clone())),
            );
        }
        if let Ok(master) = field(&player["resources"]["hls"]["stream"]) {
            self.push(Entry::new(url(master)?).with_referer(Some(p.url)));
        }
        Ok(())
    }
    pub(super) fn posts(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        if rx!(r#"class=['"]page_message['"][^>]*>\s*Post Not Found"#).is_match(&p.body) {
            return Err(Error::NotFound);
        }
        if rx!(r"^/post/[a-f0-9]{13}(?:\.html)?$").is_match(u.path()) {
            let name = og(&p.body).map_or_else(|| p.url.path().to_owned(), |t| clean(&t));
            if let Some(text) = first(
                rx!(r#"<textarea[^>]*class=['"]PostEditTA['"][^>]*>(.*?)</textarea>"#),
                &p.body,
            ) {
                for v in links(text, &p.url) {
                    self.push(Entry::new(v));
                }
            }
            self.push(Entry::new(u.clone()).with_name(Some(format!("{name}.mp4"))));
            self.title = Some(name);
            return Ok(());
        }
        self.title = first(rx!(r"/([^/]+)\.html"), u.path()).map(str::to_owned);
        let blog = rx!(r"^/blog/[a-f0-9]{13}/\d+\.html$").is_match(p.url.path());
        for block in p.body.split("class='post_el_small'").skip(1) {
            if !block.contains("post_vid_thumb") {
                continue;
            }
            let Some(raw) = first(rx!(r#"href=['"](/post/[a-f0-9]{13}(?:\.html)?)"#), block) else {
                continue;
            };
            let Some(text) = first(rx!(r"title='([^']+)'"), block) else {
                continue;
            };
            self.push(
                Entry::new(join(&p.url, raw)?).with_name(Some(format!("{}.mp4", clean(text)))),
            );
            for v in links(&decode(text), &p.url) {
                self.push(Entry::new(v));
            }
        }
        if !blog && query(u, "page").is_none() && !self.items.is_empty() {
            for raw in values(rx!(r#"<a href=['"](/[^/'"]*?\.html\?page=\d+)"#), &p.body) {
                self.push(Entry::new(join(&p.url, raw)?));
            }
        }
        Ok(())
    }
}
