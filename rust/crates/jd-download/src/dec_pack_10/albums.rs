use super::{
    Crawler, Entry, Error, HashSet, HeaderValue, Page, Pattern, Result, ajax, decode,
    extract_href_urls, field, first, join, json, leaf, number, required, rows, rx, site_host, size,
    url, values,
};
impl Crawler<'_> {
    pub(super) fn photos(&mut self, mut p: Page) -> Result<()> {
        let user = required(rx!(r"^/([^/]+)/photos"), p.url.path())?.to_owned();
        self.title = Some(user.clone());
        let hash = first(rx!(r#""hashMashter"\s*:\s*"([^"]+)""#), &p.body).map(str::to_owned);
        let endpoint = join(&p.url, &format!("/ajax/{user}/photosStream"))?;
        let mut headers = ajax(&p.url);
        let mut ids = HashSet::new();
        for page in 1..=self.options.max_pages {
            let mut last = None;
            for item in values(
                rx!(r#"(<li[^>]*class\s*=\s*"item media photo flexHeight cap size_300".*?)</li>"#),
                &p.body,
            ) {
                let Some(id) = first(rx!(r#"data-photoId\s*=\s*"(\d+)""#), item) else {
                    continue;
                };
                let Some(raw) = first(rx!(r#"data-image-url\s*=\s*"(https?://[^"]+)""#), item)
                else {
                    continue;
                };
                if !ids.insert(id.to_owned()) {
                    continue;
                }
                let image = rx!(r"/\d+x\d+\.jpg$").replace_all(raw, "/full.jpg");
                let suffix = first(rx!(r#"data-title\s*=\s*"([^"]+)""#), item)
                    .map_or_else(String::new, |s| format!("_{}", decode(s)));
                let name = format!("{user}_{:04}{suffix}.jpg", ids.len());
                self.push(Entry::new(url(&image)?).with_name(Some(name)));
                if self.full() {
                    return Ok(());
                }
                last = Some(id);
            }
            let (Some(id), Some(token)) = (last, hash.as_ref()) else {
                break;
            };
            if page == self.options.max_pages {
                break;
            }
            headers.insert(
                "hash",
                HeaderValue::from_str(token).map_err(|_| Error::Protocol)?,
            );
            p = self.request(
                &endpoint,
                &headers,
                Some(format!("lastImageId={id}")),
                false,
            )?;
            p.body = p.body.replace("\\/", "/").replace("\\\"", "\"");
        }
        Ok(())
    }
    pub(super) fn gallery(&mut self, body: &str) -> Result<()> {
        if body.contains("This page is not available") {
            return Err(Error::NotFound);
        }
        let plan = json(required(
            rx!(r"g\.plan\s*=\s*(\{.*?\})\s*;?\s*</script>"),
            body,
        )?)?;
        let d = &plan["populate"]["data"];
        let kind = &d["userinfo"]["type"];
        if number(&d["price"]).ok_or(Error::Protocol)? > 0
            || (!kind.is_null() && number(kind) != Some(1))
        {
            return Err(Error::AccountRequired);
        }
        let name = decode(&format!(
            "{} -- {}",
            field(&d["model"]["name"])?,
            field(&d["name"])?
        ));
        self.title = Some(name.clone());
        for photo in rows(&d["photos"]) {
            let id = number(&photo["idx"]).ok_or(Error::Protocol)?;
            self.push(
                Entry::new(url(&format!("https://mywikifeet.com/photos/{id}.jpg"))?)
                    .with_name(Some(format!("{name}_{id}.jpg"))),
            );
        }
        Ok(())
    }
    pub(super) fn tracks(&mut self, p: &Page) -> Result<()> {
        if p.body.contains("Альбом удален по просьбе правообладателя")
        {
            return Err(Error::NotFound);
        }
        self.title = Some(first(rx!(r"<h1>\s*([^<]+)<"), &p.body).map_or_else(
            || {
                let slug = leaf(&p.url);
                first(rx!(r"(\d{4})"), slug).map_or_else(
                    || slug.to_owned(),
                    |year| slug.replace('-', " ").replace(year, &format!("({year})")),
                )
            },
            decode,
        ));
        for row in p.body.split("<div id=\"playerDiv").skip(1) {
            let path = required(rx!(r#"(/Song/\d+/[^"<>]+)""#), row)?;
            let artist = first(rx!(r#"data-artist="([^"]+)""#), row)
                .map_or_else(String::new, |a| format!("{} - ", decode(a)));
            let re = Pattern::new(&format!(r#"href="{}"[^>]*>([^<]+)<"#, regex::escape(path)));
            let name = values(&re, row)
                .last()
                .map(|v| format!("{artist}{}.mp3", decode(v)));
            let bytes = first(rx!(r#"class="time">[^<\d]*(\d+(?:[,.]\d+)?)"#), row)
                .and_then(|s| size(&format!("{s}MB"), Some(true)));
            self.push(
                Entry::new(join(&p.url, path)?)
                    .with_name(name)
                    .with_size(bytes),
            );
        }
        Ok(())
    }
    pub(super) fn art(&mut self, p: &Page) -> Result<()> {
        if let Some((_, slug)) = p.url.path().split_once("/view/") {
            self.title = Some(slug.to_owned());
            for raw in values(
                rx!(r#""(https?://art\.ngfiles\.com/(?:comments|images|medium_views)/[^<>"]+)""#),
                &p.body,
            ) {
                self.add(raw)?;
            }
            return Ok(());
        }
        let user = p
            .url
            .host_str()
            .and_then(|h| h.strip_suffix(".newgrounds.com"))
            .ok_or(Error::InvalidUrl)?;
        self.title = Some(user.to_owned());
        let mut next = join(&p.url, "/art?page=1&isAjaxRequest=1")?;
        let headers = ajax(&p.url);
        let mut seen = HashSet::new();
        for page in 1..=self.options.max_pages {
            if !seen.insert(next.clone()) {
                break;
            }
            let body = self.request(&next, &headers, None, true)?.body;
            if body.contains("does not have any art submissions") {
                return Err(Error::NotFound);
            }
            let data = json(&body)?;
            for year in data["items"].as_object().ok_or(Error::Protocol)?.values() {
                for item in rows(year) {
                    let html = field(item)?;
                    let name = first(rx!(r#"title\s*=\s*"([^"]+)""#), html)
                        .or_else(|| first(rx!(r#"alt\s*=\s*"([^"]+)""#), html))
                        .map(decode);
                    let raw = required(
                        rx!(
                            r#"((?:https?:)?//(?:\w+\.)?newgrounds\.com/(?:(?:art|portal)/view|audio/listen)/[^<>"']+)"#
                        ),
                        html,
                    )?;
                    self.push(Entry::new(join(&p.url, raw)?).with_name(name));
                    if self.full() {
                        return Ok(());
                    }
                }
            }
            if !data["load_more"]
                .as_str()
                .is_some_and(|s| s.contains(&format!("page={}", page + 1)))
            {
                break;
            }
            let Some(raw) = data["url"].as_str().filter(|s| !s.is_empty()) else {
                break;
            };
            next = join(&p.url, raw)?;
        }
        Ok(())
    }
    pub(super) fn novel(&mut self, p: &Page) -> Result<()> {
        if rx!(r"<title>\s*404 Not Found").is_match(&p.body) {
            return Err(Error::NotFound);
        }
        if rx!(r"^/novel/").is_match(p.url.path()) {
            let name = first(rx!(r#"BOOK_NAME\s*=\s*"([^"]+)""#), &p.body);
            if let Some(cover) = first(rx!(r#"BOOK_COVER\s*=\s*"(https?://[^"]+)""#), &p.body) {
                self.push(Entry::new(url(cover)?).with_name(name.map(|s| format!("{s}.jpg"))));
            }
            for link in extract_href_urls(&p.body, &p.url) {
                if site_host(&link) == Some("novelcool.com")
                    && rx!(r"^/chapter/").is_match(link.path())
                {
                    self.push(Entry::new(link));
                }
            }
            return Ok(());
        }
        let series = first(
            rx!(r#"class="ifont-arrow-left ifont-white ifont-small"></span>([^<]+)</a>"#),
            &p.body,
        )
        .map(decode);
        let n = first(
            rx!(r"(?:Chapter|Cap-tulo|Capitulo)-([0-9-]+)"),
            p.url.path(),
        )
        .map(|s| s.replace('-', "."));
        let id = n
            .as_deref()
            .or_else(|| first(rx!(r#"cur_chapter_id\s*=\s*"(\d+)"#), &p.body))
            .unwrap_or_else(|| leaf(&p.url));
        let package = format!("{} - {id}", series.as_deref().unwrap_or("Unknown novel"));
        let prefix = if series.is_some() && n.is_some() {
            &package
        } else {
            id
        };
        for raw in values(
            rx!(r#"<option[^>]*value="(https[^"]+)"[^>]*>\d+/\d+</option>"#),
            &p.body,
        ) {
            let name = format!("{prefix} - {}.webp", self.items.len() + 1);
            self.push(Entry::new(url(raw)?).with_name(Some(name)));
        }
        if self.items.is_empty() && p.body.contains("chapter-start-mark") {
            return Err(Error::Unsupported);
        }
        self.title = Some(package);
        Ok(())
    }
}
