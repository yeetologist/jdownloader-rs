use super::{
    Crawler, Entry, Error, HashSet, Page, Pattern, Result, Site, decode, field, first,
    is_container, join, json, leaf, parse_http_url, required, rows, rx, size, title, url, values,
};

impl Crawler<'_> {
    pub(super) fn ccc(&mut self, p: &Page) -> Result<()> {
        let s = &p.body;
        if p.url.path().starts_with("/c/") {
            for raw in values(rx!(r#"<a\s+href=["'](/v/[^"']+)"#), s) {
                self.push(Entry::new(join(&p.url, raw)?));
            }
            return Ok(());
        }
        self.title = Some(
            first(
                rx!(r#"content=["']([^"']+)["']\s+property=["']og:title"#),
                s,
            )
            .or_else(|| {
                first(
                    rx!(r#"property=["']og:title["']\s+content=["']([^"']+)"#),
                    s,
                )
            })
            .map_or_else(|| p.url.path().to_owned(), decode),
        );
        let mut links = Vec::new();
        for a in values(rx!(r"(<a\s+.*?</a>)"), s) {
            if rx!(r#"class=["'][^"']*\bdownload\b"#).is_match(a)
                && let Some(raw) = first(rx!(r#"href=["'](https?://[^"']+)"#), a)
            {
                let bytes =
                    first(rx!(r#"class=["']size["']>([^<]+)"#), a).and_then(|x| size(x, None));
                links.push(Entry::new(url(raw)?).with_size(bytes));
            }
        }
        if links.is_empty() {
            for raw in values(
                rx!(r#"href=["'](https?://[^"']+\.(?:mp4|webm|mp3|opus))["']"#),
                s,
            ) {
                self.add(raw)?;
            }
        }
        let sized = links.iter().any(|e| e.size.is_some());
        for e in links {
            if !sized || e.size.is_some() {
                self.push(e);
            }
        }
        Ok(())
    }

    pub(super) fn metalink(&mut self, p: &Page) -> Result<()> {
        if rx!(r"<!DOCTYPE|<!ENTITY").is_match(&p.body) {
            return Err(Error::Protocol);
        }
        self.title = first(rx!(r"<identity>([^<]+)</identity>"), &p.body).map(decode);
        for block in values(rx!(r"(<file\b[^>]*>.*?</file>)"), &p.body) {
            let name = first(rx!(r#"<file\b[^>]*\bname=["']([^"']+)"#), block).map(decode);
            let bytes = first(rx!(r"<size>\s*(\d+)"), block).and_then(|s| s.parse().ok());
            for raw in values(rx!(r"<url\b[^>]*>\s*(.*?)\s*</url>"), block) {
                let raw = raw
                    .strip_prefix("<![CDATA[")
                    .and_then(|s| s.strip_suffix("]]>"))
                    .unwrap_or(raw);
                if let Some(target) = parse_http_url(raw, None) {
                    self.push(Entry::new(target).with_name(name.clone()).with_size(bytes));
                }
            }
        }
        Ok(())
    }

    pub(super) fn gallery(&mut self, p: &Page) -> Result<()> {
        let sims = self.site == Site::Sims;
        self.title = if sims {
            Some(
                leaf(self.source)
                    .trim_end_matches(".html")
                    .replace('-', " "),
            )
        } else {
            title(&p.body).or_else(|| Some(p.url.path().to_owned()))
        };
        for a in values(rx!(r"(<a\b.*?</a>)"), &p.body) {
            let Some(raw) = first(rx!(r#"href=["']([^"']+)"#), a) else {
                continue;
            };
            let Some(target) = parse_http_url(raw, Some(&p.url)).filter(|t| self.allowed(t)) else {
                continue;
            };
            if sims && rx!(r"/getfile\.php\?file=[0-9]+").is_match(target.as_str()) {
                let name = first(rx!(r">([^<]+)</a>"), a).map(decode);
                let bytes = p
                    .body
                    .split_once(a)
                    .and_then(|(_, s)| {
                        first(
                            rx!(r#"^\s*</td>\s*<td class="hidden-phone hidden-tablet">([^<]+)"#),
                            s,
                        )
                    })
                    .and_then(|s| size(s, None));
                self.push(Entry::new(target).with_name(name).with_size(bytes));
            } else if !sims
                && (rx!(r"^/((fotos|photos)/(foto|photo)|videos?/video)/[0-9]+/?$")
                    .is_match(target.path())
                    || self.source.path().starts_with("/sedcards/")
                        && is_container(&target)
                        && !target.path().starts_with("/sedcards/"))
            {
                self.push(Entry::new(target));
            }
        }
        if self.items.is_empty() {
            Err(Error::Protocol)
        } else {
            Ok(())
        }
    }

    pub(super) fn cima(&mut self, p: &Page) -> Result<()> {
        if let Some(block) = first(rx!(r#"<div id=["']pm-download["'](.*?)</div>"#), &p.body)
            .or_else(|| {
                first(
                    rx!(r#"<div id=["']Season\d+["'] class=["']tabcontent["'](.*?)</div>"#),
                    &p.body,
                )
            })
        {
            for raw in values(rx!(r#"href=["']([^"']+)"#), block) {
                self.push(Entry::new(join(&p.url, raw)?));
            }
        }
        Ok(())
    }

    pub(super) fn rip(&mut self, p: &Page) -> Result<()> {
        let (id, slug) = leaf(self.source).split_once('-').ok_or(Error::Protocol)?;
        self.title = Some(slug.replace('-', " "));
        let endpoint = join(&p.url, "/wp-content/themes/chocowp/ajax.php")?;
        let ajax = |c: &mut Self, suffix: &str| {
            json(
                &c.request(&endpoint, Some(format!("data_id={id}&{suffix}")), true)?
                    .body,
            )
        };
        let images = ajax(self, "scr_page=1&type=screens")?;
        for raw in values(
            rx!(r#"so_galery_img"[^<]*src="(https?://[^"]+)"#),
            field(&images["scr_str"]).unwrap_or_default(),
        ) {
            self.add(raw)?;
        }
        if self.full() {
            return Ok(());
        }
        let links = ajax(self, "scr_page=1&type=links")?;
        let mut seen = HashSet::new();
        for num in values(rx!(r#"data-num="(\d+)""#), field(&links["fo_str"])?)
            .filter(|n| seen.insert(*n))
            .take(self.options.max_pages)
        {
            if self.full() {
                break;
            }
            let result = ajax(self, &format!("type=curr_link&num_link={num}"))?;
            for raw in values(
                rx!(r#"so_dwn_lnks so_dwn_curr_lnk"[^>]*href="(https?://[^"]+)"#),
                field(&result["fo_str"])?,
            ) {
                self.add(raw)?;
            }
        }
        if seen.is_empty() {
            return Err(Error::Protocol);
        }
        Ok(())
    }

    pub(super) fn mail(&mut self, p: &Page) -> Result<()> {
        let root = self.source.path().trim_end_matches("/photo");
        let Some(album) = self
            .source
            .query()
            .and_then(|s| s.strip_prefix("album_id="))
        else {
            self.title = Some(root.rsplit('/').next().unwrap_or_default().to_owned());
            let ids = required(rx!(r#""albumsAll"\s*:\s*(\[.*?\])"#), &p.body)?;
            for id in rows(&json(ids)?) {
                let mut target = self.source.clone();
                target.query_pairs_mut().append_pair("album_id", field(id)?);
                self.push(Entry::new(target));
            }
            return Ok(());
        };
        self.title = first(rx!(r#"<h1 class="l-header1">([^<]+)"#), &p.body).map(decode);
        let count = |re: &Pattern| {
            first(re, &p.body)
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or_default()
        };
        let step = count(rx!(r#""imagesOffset"\s*:\s*"?(\d+)"#));
        let total = count(rx!(r#""imagesTotal"\s*:\s*"?(\d+)"#));
        let mut body = p.body.clone();
        for page in 1..=self.options.max_pages {
            let before = self.items.len();
            for raw in values(
                rx!(r#""(https?://my\.mail\.ru/[^"]+/photo/\d+/\d+\.html)""#),
                &body,
            ) {
                let target = url(raw)?;
                let name = leaf(&target).replace(".html", ".jpg");
                self.push(Entry::new(target).with_name(Some(name)));
            }
            let offset = page.saturating_mul(step);
            if self.full()
                || before == self.items.len()
                || step == 0
                || offset >= total
                || page == self.options.max_pages
            {
                break;
            }
            let next = url(&format!(
                "https://my.mail.ru{root}/ajax?ajax_call=1&func_name=photo.photostream&mna=false&mnb=false&encoding=windows-1251&arg_offset={offset}&arg_marker={}&arg_album_id={album}",
                page % 1000
            ))?;
            body = self.get(&next)?.body.replace('\\', "");
        }
        Ok(())
    }
}
