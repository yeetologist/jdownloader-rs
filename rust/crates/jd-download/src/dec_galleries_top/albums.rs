use super::{Error, Gallery, Url, first, join, leaf, rx};
use crate::hostweb::text::size;
use serde_json::Value;

pub(super) fn json(body: &str) -> Result<Value, Error> {
    serde_json::from_str(body).map_err(|_| Error::Protocol)
}
fn embedded(body: &str) -> Option<Value> {
    serde_json::Deserializer::from_str(body.trim_start())
        .into_iter()
        .next()?
        .ok()
}
impl Gallery<'_> {
    pub(super) fn church(&mut self) -> Result<(), Error> {
        let root = self.root.clone();
        let id = leaf(&root);
        let mut total = None;
        for number in 1..=self.pages {
            let suffix = if number == 1 {
                String::new()
            } else {
                format!("/images?page={number}")
            };
            let page = self.get(&join(&root, &format!("/api/albums/{id}{suffix}"))?)?;
            let data = json(&page.body)?;
            if number == 1 {
                let album = &data["album"];
                self.title(
                    album["title"]
                        .as_str()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or(id),
                );
                total = album["images_count"].as_u64();
            }
            let before = self.items.len();
            for image in data["images"].as_array().ok_or(Error::Protocol)? {
                let key = image["encoded_id"].as_str().ok_or(Error::Protocol)?;
                self.add(
                    &root,
                    &format!("/img/{key}"),
                    image["original_filename"].as_str(),
                    image["size_bytes"].as_u64(),
                    false,
                );
            }
            if self.done()
                || before == self.items.len()
                || total == u64::try_from(self.items.len()).ok()
                || number as u64 >= data["pagination"]["last_page"].as_u64().unwrap_or(1)
            {
                break;
            }
        }
        Ok(())
    }

    pub(super) fn cyberdrop(&mut self) -> Result<(), Error> {
        let root = self.root.clone();
        if root.host_str().is_some_and(|h| h.starts_with("fs-"))
            || rx!(r"^/[ef]/").is_match(root.path())
        {
            self.add(&root, root.as_str(), None, None, false);
            return Ok(());
        }
        let page = self.get(&root)?;
        let base = &page.url;
        if rx!(r"^/[ef]/").is_match(base.path()) {
            self.add(base, base.as_str(), None, None, false);
            return Ok(());
        }
        let b = &page.body;
        if let Some(build) = first(rx!(r#""buildId"\s*:\s*"([\w-]+)"#), b)
            && !self.done()
        {
            self.get(&join(
                base,
                &format!("/_next/data/{build}/a/{}.json", leaf(base)),
            )?)?;
        }
        self.title(
            first(
                rx!(r#"const albumData\s*=\s*\{[^}]*?\bname\s*:\s*'([^']+)'"#),
                b,
            )
            .or_else(|| first(rx!(r#"<h1[^>]*id=["']title["'][^>]*>([^<]+)"#), b))
            .unwrap_or_else(|| leaf(base)),
        );
        if let Some(m) = rx!(r"dynamicEl\s*:\s*").find(b)
            && let Some(Value::Array(rows)) = embedded(&b[m.end()..])
        {
            for row in rows {
                if let Some(raw) = row["downloadUrl"].as_str() {
                    let bytes = row["subHtml"]
                        .as_str()
                        .and_then(|s| first(rx!(r"([\d.]+ [a-z]{2,5})$"), s))
                        .and_then(|s| size(s, None));
                    self.add(base, raw, None, bytes, false);
                }
            }
        }
        if self.items.is_empty() {
            for block in
                rx!(r#"<div[^>]*class=["']image-container column["'][^>]*>.*?</p>\s*</div>"#)
                    .find_iter(b)
            {
                let html = block.as_str();
                if let Some(raw) = first(rx!(r#"href=["'](https?://[^"']+|/[dfv]/[^"']+)"#), html) {
                    let name = first(rx!(r#"(?:title=["']|class=["']name["']>)([^"'<>]+)"#), html);
                    let bytes = first(rx!(r#"file-size["'][^>]*>\s*([\d.]+\s*[a-z]+)"#), html)
                        .and_then(|s| size(s, None));
                    self.add(base, raw, name, bytes, false);
                }
            }
        }
        Ok(())
    }

    pub(super) fn saint(&mut self, base: &Url, b: &str) {
        self.title(
            first(rx!(r"<title>([^<]+) - Saint Video Hosting"), b)
                .or_else(|| first(rx!(r"<h1[^>]*>([^<]+)"), b))
                .unwrap_or_else(|| leaf(base)),
        );
        for row in rx!(r#"<tr[^>]*file-list__file[^>]*>.*?</tr>"#).find_iter(b) {
            let s = row.as_str();
            if let Some(url) = first(rx!(r"file_dwn\('([^']+)'\)"), s) {
                self.add(
                    base,
                    url,
                    first(rx!(r#"class="filename"[^>]*>([^<]+)"#), s),
                    first(rx!(r#"class="fs" data="(\d+)"#), s).and_then(|x| x.parse().ok()),
                    false,
                );
            }
        }
        if !self.items.is_empty() {
            return;
        }
        if self.items.is_empty() {
            for tag in rx!(r#"<[^>]+data-id=[^>]+>"#).find_iter(b) {
                let s = tag.as_str();
                if let Some(id) = first(rx!(r#"data-id=["']([\w-]+)"#), s) {
                    self.add(
                        base,
                        &format!("/d/{id}"),
                        first(rx!(r#"data-name=["']([^"']+)"#), s),
                        first(rx!(r#"data-size=["'](\d+)"#), s).and_then(|x| x.parse().ok()),
                        false,
                    );
                }
            }
        }
        if !self.items.is_empty() {
            return;
        }
        if let Some(m) = rx!(r"const[^>]*?FILES[^>]*?=\s*").find(b)
            && let Some(Value::Array(files)) = embedded(&b[m.end()..])
        {
            for file in files {
                let id = match &file["id"] {
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    _ => continue,
                };
                self.add(
                    base,
                    &format!("/d/{id}"),
                    file["name"].as_str(),
                    file["size"]
                        .as_u64()
                        .or_else(|| file["size"].as_str()?.parse().ok()),
                    false,
                );
            }
        }
    }

    pub(super) fn imgur(&mut self) -> Result<(), Error> {
        let root = self.root.clone();
        let path = root.path().trim_end_matches('/');
        let id = leaf(&root).rsplit('-').next().ok_or(Error::InvalidUrl)?;
        if !path.trim_start_matches('/').contains('/') {
            self.add(&root, &format!("/download/{id}"), None, None, false);
            return Ok(());
        }
        let page = self.get(&root)?;
        let b = &page.body;
        if let Some(sub) = path.strip_prefix("/r/") {
            self.title(sub);
            if !sub.contains('/') {
                return self.posts(&root, b);
            }
        } else {
            let title =
                first(rx!(r"<title>\s*(.*?)\s*-\s*(?:Album on )?Imgur\s*<"), b).unwrap_or(id);
            self.title(&format!("- - {title} - {id}"));
        }
        let inline = rx!(r"\bimage\s*:\s*")
            .find(b)
            .and_then(|m| embedded(&b[m.end()..]));
        let data = if let Some(v) = inline.or_else(|| json(b).ok()) {
            v
        } else if path.starts_with("/r/") {
            for cap in rx!(r#"<div id="([a-z0-9]+)" class="post-image-container"#).captures_iter(b)
            {
                self.add(&root, &format!("/download/{}", &cap[1]), None, None, false);
            }
            return Ok(());
        } else {
            let endpoint = if path.starts_with("/gallery/") {
                format!("/gallery/{id}/album_images/hit.json?all=true")
            } else {
                format!("/ajaxalbums/getimages/{id}/hit.json?all=true")
            };
            json(&self.get(&join(&root, &endpoint)?)?.body)?
        };
        let data = data.get("data").unwrap_or(&data);
        let album = data.get("album_images").unwrap_or(data);
        if let Some(images) = album["images"].as_array() {
            for image in images {
                let key = image["hash"]
                    .as_str()
                    .or_else(|| image["id"].as_str())
                    .ok_or(Error::Protocol)?;
                let kind = if image["is_album"] == true {
                    "a"
                } else {
                    "download"
                };
                self.add(
                    &root,
                    &format!("/{kind}/{key}"),
                    None,
                    image["size"].as_u64(),
                    false,
                );
            }
        } else {
            self.add(&root, &format!("/download/{id}"), None, None, false);
        }
        Ok(())
    }
    fn posts(&mut self, root: &Url, html: &str) -> Result<(), Error> {
        let mut b = html.to_owned();
        for n in 1..=self.pages + 1 {
            let before = self.items.len();
            for c in rx!(r#"<div id="([a-z0-9]+)" class="post""#).captures_iter(&b) {
                self.add(
                    root,
                    &format!("{}/{}", root.path().trim_end_matches('/'), &c[1]),
                    None,
                    None,
                    false,
                );
            }
            if self.done() || before == self.items.len() {
                break;
            }
            b = self
                .get(&join(
                    root,
                    &format!(
                        "{}/new/page/{n}/hit?scrolled",
                        root.path().trim_end_matches('/')
                    ),
                )?)?
                .body;
        }
        Ok(())
    }
}
