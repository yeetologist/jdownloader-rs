use super::{
    Crawler, Entry, Error, Page, Result, Url, decode, extract_href_urls, field, files, first, join,
    leaf, rows, rx, title, url, values,
};
impl Crawler<'_> {
    pub(super) fn football(&mut self, u: &Url) -> Result<()> {
        let lang = first(rx!(r"^/([a-z]{2})/clips/"), u.path()).unwrap_or("es");
        let data = self.data(&url(&format!(
            "https://onefootball.com/proxy-web-experience/{lang}/tv-hub/videos/{}",
            leaf(u)
        ))?)?;
        if data.is_null() {
            return Err(Error::NotFound);
        }
        self.title = Some(field(&data["title"])?.to_owned());
        for item in rows(&data["videojsPlayer"]["playlist"]) {
            if let Some(poster) = item["poster"].as_str() {
                self.add(poster)?;
            }
            for source in rows(&item["sources"]) {
                self.add(field(&source["src"])?)?;
            }
        }
        Ok(())
    }
    pub(super) fn episodes(&mut self, p: &Page) -> Result<()> {
        self.title = title(&p.body);
        for re in [
            rx!(r#""([^"]*\.(?:webm|mkv))""#),
            rx!(r#""(/files/[^"]*\.(?:srt|vtt))""#),
        ] {
            let mut urls = values(re, &p.body).peekable();
            if urls.peek().is_none() {
                return Err(Error::Protocol);
            }
            for raw in urls {
                self.push(Entry::new(join(&p.url, raw)?).with_referer(Some(p.url.clone())));
            }
        }
        Ok(())
    }
    pub(super) fn news(&mut self, p: &Page) -> Result<()> {
        self.title = first(
            rx!(r"<title>\s*([^<]+)\s+-\s+153News\.net\s+-\s+Because\s+Censorship\s+Kills"),
            &p.body,
        )
        .or_else(|| first(rx!(r#"var videotitle\s*=\s*"([^"]+)""#), &p.body))
        .map(decode)
        .or_else(|| title(&p.body));
        for tag in values(rx!(r"(<source[^>]+>)"), &p.body) {
            let Some(src) = first(rx!(r#"src\s*=\s*["']([^"']+)"#), tag) else {
                continue;
            };
            let Some(res) = first(rx!(r#"res\s*=\s*["']([^"']+)"#), tag) else {
                continue;
            };
            let link = join(&p.url, src)?;
            let ext = first(rx!(r"(\.[a-z0-9]{2,5})$"), leaf(&link)).unwrap_or(".mp4");
            let name = self
                .title
                .as_ref()
                .map(|s| format!("{}_{res}{ext}", s.trim()));
            self.push(Entry::new(link).with_name(name));
        }
        Ok(())
    }
    pub(super) fn mirrors(&mut self, p: &Page) -> Result<()> {
        self.title = title(&p.body).map(|s| {
            rx!(r"^Watch\s*|\s*Online For Free$")
                .replace_all(&s, "")
                .into_owned()
        });
        for raw in values(rx!(r#"Base64\.decode\s*\(\s*"([^"]+)"#), &p.body) {
            self.add(&files::b64(raw)?)?;
        }
        if let Some(id) = first(rx!(r"/watch/\w+-([^/.]+)"), p.url.path()) {
            for link in extract_href_urls(&p.body, &p.url) {
                if link != p.url
                    && link
                        .path()
                        .strip_prefix("/watch/")
                        .is_some_and(|s| s.contains(id))
                {
                    self.push(Entry::new(link));
                }
            }
        }
        Ok(())
    }
    pub(super) fn scene(&mut self, u: &Url) -> Result<()> {
        let slug = leaf(u);
        let mut p = self.get(&url(&format!(
            "https://www.naughtyamerica.com/scene/{slug}"
        ))?)?;
        if let Some(dest) = first(
            rx!(r#"Redirecting to <a\s*href\s*=\s*"(https?://[^"]+)""#),
            &p.body,
        ) {
            p = self.get(&url(dest)?)?;
        }
        self.title = Some(slug.to_owned());
        if let Some(raw) = first(rx!(r#"file\s*:\s*"(https?://[^<>"]+)""#), &p.body) {
            self.push(Entry::new(url(raw)?).with_name(Some(format!("{slug}.mp4"))));
            return Ok(());
        }
        for raw in values(
            rx!(r#"<source[^>]*src=["']([^"']+/trailers/[^"']+\.mp4[^"']*)"#),
            &p.body,
        ) {
            self.push(Entry::new(join(&p.url, raw)?).with_name(Some(format!("{slug}.mp4"))));
        }
        if self.items.is_empty() {
            return Err(Error::AccountRequired);
        }
        Ok(())
    }
    pub(super) fn oracle(&mut self, p: &Page) -> Result<()> {
        if !p.url.path().ends_with(".getPDF") {
            return Err(if p.body.contains("globalConsData") {
                Error::Unsupported
            } else {
                Error::AccountRequired
            });
        }
        let mut base = None;
        let mut pages = Vec::new();
        for raw in values(rx!(r#"<script src="([^"]+)""#), &p.body).take(self.options.max_pages) {
            let script = self.get(&join(&p.url, raw)?)?;
            if base.is_none()
                && let Some(path) = first(
                    rx!(r#"bookConfig\.largePath\s*=\s*"([^"]+)""#),
                    &script.body,
                )
            {
                base = Some(join(&script.url, path)?);
            }
            if pages.is_empty() {
                pages = values(rx!(r#"page:\s*"(\d+)""#), &script.body)
                    .take(self.options.max_items)
                    .map(str::to_owned)
                    .collect();
                if !pages.is_empty() {
                    self.title = first(rx!(r#"caption:\s*"([^"]+)""#), &script.body).map(decode);
                }
            }
            if base.is_some() && !pages.is_empty() {
                break;
            }
        }
        if self.title.is_none() {
            self.title = p
                .url
                .query_pairs()
                .find(|(k, _)| k == "p_url")
                .map(|(_, v)| v.into_owned());
        }
        let base = base.ok_or(Error::Protocol)?;
        for n in pages {
            self.push(
                Entry::new(url(&format!("{base}{n}.jpg"))?).with_name(Some(format!("{n}.jpg"))),
            );
        }
        Ok(())
    }
}
