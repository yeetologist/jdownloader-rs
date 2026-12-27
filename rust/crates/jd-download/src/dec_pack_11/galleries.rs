use super::{
    Crawler, Entry, Error, HashSet, Page, Pattern, Result, decode, extract_href_urls,
    extract_plaintext_urls, field, first, join, json, leaf, required, rows, rx, site_host, title,
    url, values,
};

impl Crawler<'_> {
    pub(super) fn gallery(&mut self, p: &Page) -> Result<()> {
        let b = &p.body;
        let slug = leaf(&p.url).trim_end_matches(".html").replace('-', " ");
        let (name, images) = match self.site {
            "porn3dx.com" => return self.post(p),
            "bestporncomix.com" => {
                let preferred = rx!(r#"/ImageObject"\s+data-pswp-src="(https://[^"]+)"#);
                (
                    first(rx!(r"<title>([^<]+) - \| 18\+ Porn Comics</title>"), b),
                    if preferred.is_match(b) {
                        preferred
                    } else {
                        rx!(r#"data-pswp-src="(https://[^"]+)"#)
                    },
                )
            }
            "porncomix.online" | "comixzilla.com" => (
                first(
                    rx!(r"<title>Reading ([^<]+) PornComix Online - Porn Comics</title>"),
                    b,
                ),
                rx!(r#"img id="image-\d+"\s+src="([^"]+)"#),
            ),
            "porncomixone.net" => (
                first(rx!(r"<title>([^<]+) &bull; Porn Comics One</title>"), b),
                rx!(r#"(/gallery/[^<>"']+)"#),
            ),
            "prettynubiles.com" => (None, rx!(r#"class="item"\s+data-src="([^"]+)"#)),
            _ => return self.chapter(p),
        };
        self.title = Some(name.map_or(slug, decode));
        for raw in values(images, b) {
            self.push(Entry::new(join(&p.url, raw)?));
        }
        Ok(())
    }
    fn chapter(&mut self, p: &Page) -> Result<()> {
        let b = &p.body;
        let series = required(rx!(r"^/[^/]+/([^/]+)"), p.url.path())?;
        let links = extract_href_urls(b, &p.url)
            .into_iter()
            .chain(extract_plaintext_urls(b, None));
        if p.url.path().trim_matches('/').split('/').count() == 2 {
            for link in links {
                if matches!(
                    site_host(&link),
                    Some(
                        "gedecomix.com"
                            | "porncomixinfo.net"
                            | "porncomixinfo.com"
                            | "binalbro.com"
                    )
                ) && link.path().split('/').nth(2) == Some(series)
                    && link.path().trim_matches('/').split('/').count() > 2
                {
                    self.push(Entry::new(link));
                }
            }
            return Ok(());
        }
        self.title = Some(
            title(b)
                .as_deref()
                .unwrap_or_else(|| p.url.path())
                .trim_end_matches(" - Porn Comics")
                .to_owned(),
        );
        if let Some(data) = first(rx!(r"chapter_preloaded_images\s*=\s*(\[[^\]]+\])"), b) {
            for item in rows(&json(data)?) {
                self.add(field(&item["src"])?)?;
            }
        } else {
            let mut pages = HashSet::new();
            for raw in values(rx!(r#"="image-\d+"\s*(?:data-)?src="(https?://[^"]+)"#), b) {
                let page = first(rx!(r"/0*(\d+)\.jpe?g$"), raw)
                    .or_else(|| first(rx!(r"/page-+\((\d+)\)\.jpe?g"), raw));
                if page.is_none_or(|n| pages.insert(n)) {
                    self.add(raw)?;
                }
            }
        }
        let mut fallback = Vec::new();
        for link in links {
            let path = link.path().to_ascii_lowercase();
            if path.ends_with("cover.jpg") || path.ends_with("cover.webp") {
                self.push(Entry::new(link));
            } else if rx!(r"\.webp$").is_match(&path) {
                fallback.push(link);
            }
        }
        if self.items.is_empty() {
            for link in fallback {
                self.push(Entry::new(link));
            }
        }
        Ok(())
    }
    fn post(&mut self, p: &Page) -> Result<()> {
        let b = &p.body;
        let id = required(rx!(r"/post/(\d+)"), p.url.path())?;
        let slug = first(&Pattern::new(&format!(r"(?i)/post/{id}/([a-z0-9_-]+)")), b);
        let author = first(
            rx!(r#"href="https?://[^/]+/tag/([^"]+)" class="tag-artist""#),
            b,
        )
        .or_else(|| {
            first(
                rx!(r#"class="avatar-link" href="https?://[^/]+/([^/"]+)""#),
                b,
            )
        });
        let (package, base) = match (slug, author) {
            (Some(s), Some(a)) => (format!("{a} - {s}"), format!("{a}_{id}_{s}")),
            (Some(s), None) => (s.to_owned(), format!("{id}_{s}")),
            _ => (id.to_owned(), id.to_owned()),
        };
        self.title = Some(package);
        for (i, raw) in values(
            rx!(r#"(https?://iframe\.mediadelivery\.net/embed/[^"']+)"#),
            b,
        )
        .enumerate()
        {
            let prefix = if author.is_some() && slug.is_some() {
                base.replacen(&format!("_{id}_"), &format!("_ {id}_"), 1)
            } else {
                base.clone()
            };
            self.push(
                Entry::new(url(raw)?)
                    .with_name(Some(format!("{prefix}_{}.mp4", i + 1)))
                    .with_referer(Some(p.url.clone())),
            );
        }
        if !self.items.is_empty() {
            return Ok(());
        }
        if let Some(raw) = first(rx!(r#"(https?://[^/"']+/videos/embed/[a-f0-9-]+)"#), b) {
            return self.add(raw);
        }
        let mut images = values(
            rx!(r#"data-full-url="(https?://[^/]+/post/\d+/[a-f0-9]+\.jpg)"#),
            b,
        )
        .map(url)
        .collect::<Result<Vec<_>>>()?;
        if images.is_empty() {
            if let Some(list) = first(rx!(r#""image":\s*(\[[^\]]+\])"#), b) {
                for v in rows(&json(list)?) {
                    images.push(url(field(v)?)?);
                }
            } else if let Some(ld) = first(
                rx!(r#"<script type="application/ld\+json">(.*?)</script>"#),
                b,
            ) {
                for raw in values(rx!(r#""contentUrl"\s*:\s*"(https?://[^"]+)"#), ld) {
                    images.push(url(raw)?);
                }
            }
        }
        if images.is_empty() {
            if let Some(raw) = first(rx!(r"(https?://media\.[^/]+/post/\d+/large\.[a-z]+)"), b) {
                let ext = raw.rsplit('.').next().unwrap_or("jpg");
                self.push(Entry::new(url(raw)?).with_name(Some(format!("{base}.{ext}"))));
            } else if b.contains("<title>Porn3dx</title>") {
                return Err(Error::NotFound);
            }
        }
        let width = images.len().to_string().len();
        for (i, image) in images.into_iter().enumerate() {
            let ext = leaf(&image).rsplit_once('.').map_or("jpg", |(_, e)| e);
            let file = format!("{base}_{:0width$}.{ext}", i + 1);
            self.push(Entry::new(image).with_name(Some(file)));
        }
        Ok(())
    }
}
