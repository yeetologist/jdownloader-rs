use super::{
    Crawl, Entry, Error, HeaderMap, Page, Result, Url, cid, decode, first, id, join, json, leaf,
    listings, param, rows, rx, size, unescape,
};
use crate::hostweb::{redirect, text::Pattern};

fn title(re: &Pattern, s: &str) -> Option<String> {
    first(re, s).map(|v| decode(v.trim()))
}

fn max_page(re: &Pattern, s: &str) -> usize {
    re.captures_iter(s)
        .filter_map(|c| c.get(1)?.as_str().parse().ok())
        .max()
        .unwrap_or(1)
}

impl Crawl<'_> {
    pub(super) fn microsoft(&mut self, u: &Url) -> Result<()> {
        if u.host_str() == Some("go.microsoft.com") {
            let res = self
                .web
                .api
                .get(u, &HeaderMap::new(), None)
                .map_err(|_| Error::Network)?;
            if let Some(delay) = crate::retry::response_delay(&res) {
                return Err(Error::RateLimited(Some(std::time::Duration::from_secs(
                    delay,
                ))));
            }
            if res.status() == 429 {
                return Err(Error::RateLimited(None));
            }
            let target = redirect(res.status(), res.headers(), u).ok_or(Error::NotFound)??;
            self.add(Entry::new(join(u, target.as_str())?));
            return Ok(());
        }
        let page = self.get(u)?;
        if let Some(raw) = first(
            rx!(r"window\.__DLCDetails__\s*=\s*(\{.*?\})\s*;?\s*</script>"),
            &page.body,
        ) {
            let v = json(raw)?;
            let details = &v["dlcDetailsView"];
            self.package = Some(id(&details["downloadTitle"])?);
            for f in rows(&details["downloadFile"])?
                .iter()
                .take(self.options.max_items)
            {
                self.add(listings::file(join(u, &id(&f["url"])?)?, f));
            }
            return Ok(());
        }
        let key = param(u, "id").ok_or(Error::InvalidUrl)?;
        let body = self
            .get(&join(u, &format!("confirmation.aspx?id={key}"))?)?
            .body;
        self.package = title(rx!(r#"class="title">([^<]+)"#), &body)
            .or_else(|| Some(format!("Microsoft.com download {key}")));
        let table =
            first(rx!(r#"class="chooseFile jsOff">(.*?)</div>"#), &body).ok_or(Error::Protocol)?;
        let mut lines: Vec<_> = rx!(r"<tr[^>]*>.*?</tr>")
            .find_iter(table)
            .map(|m| m.as_str())
            .collect();
        if lines.is_empty() {
            lines.push(&body);
        }
        for row in lines {
            if let Some(url) = first(
                rx!(r#"href="(https?://download\.microsoft\.com/download/[^"]+)"#),
                row,
            ) {
                let name = title(rx!(r#"class="file-name-view1">([^<]+)"#), row);
                let bytes = first(rx!(r#"class="file-size(?:-view1)?">([^<]+)"#), row)
                    .and_then(|v| size(v, None));
                self.add(Entry::new(join(u, url)?).with_name(name).with_size(bytes));
                if self.full() {
                    break;
                }
            }
        }
        Ok(())
    }

    pub(super) fn ipfs(&mut self, u: &Url) -> Result<()> {
        let mut probe = u.clone();
        let wanted = u
            .query()
            .and_then(|q| q.strip_prefix("filename="))
            .map(unescape);
        if wanted.is_some() {
            probe.set_query(None);
            probe.set_path(&format!("{}/", u.path()));
        }
        let res = self.web.get_headers(&probe, &HeaderMap::new())?;
        match res.status().as_u16() {
            404 | 410 => return Err(Error::NotFound),
            403 => return Err(Error::Restricted),
            200..300 => (),
            _ => return Err(Error::Network),
        }
        let length = res
            .headers()
            .get("content-length")
            .and_then(|s| s.to_str().ok()?.parse().ok());
        if res
            .headers()
            .get("content-type")
            .and_then(|s| s.to_str().ok())
            .is_some_and(|s| s.contains("html"))
        {
            let body = crate::hostweb::read_text(res)?;
            if rx!(r"Index\s*of\s*/ipfs/").is_match(&body) {
                self.package = title(rx!(r"<title>([^<]+)"), &body);
                for c in rx!(r#"/ipfs/([^/?"]+)\?filename=([^"]+)""#).captures_iter(&body) {
                    let (_, [key, raw]) = c.extract();
                    if !cid(key) {
                        continue;
                    }
                    let name = decode(&unescape(raw));
                    let selected = wanted.as_ref() == Some(&name);
                    if selected {
                        self.items.clear();
                    }
                    self.add(Entry::new(join(u, &format!("/ipfs/{key}/"))?).with_name(Some(name)));
                    if selected || self.full() && wanted.is_none() {
                        break;
                    }
                }
                return Ok(());
            }
        }
        self.add(
            Entry::new(probe)
                .with_name(wanted.or_else(|| leaf(u).ok().map(unescape)))
                .with_size(length),
        );
        Ok(())
    }

    pub(super) fn html(&mut self, site: &str, u: &Url) -> Result<()> {
        if site == "depositfiles.com" {
            return self.deposit(u);
        }
        if site == "adrive.com" {
            return self.adrive(u);
        }
        let page = self.get(u)?;
        match site {
            "data.hu" => self.data_hu(page),
            "baseshare.com" => self.baseshare(page),
            "bigfile.cc" => {
                if page.body.contains("/images/404.png") {
                    return Err(Error::NotFound);
                }
                for m in rx!(r#"class="urlfile".*?</tr>"#)
                    .find_iter(&page.body)
                    .take(self.options.max_items)
                {
                    let row = m.as_str();
                    let name = title(rx!(r#"class="urlfile">([^<]+)"#), row);
                    let bytes = first(rx!(r#"font-size:70%;?"[^>]*>([^<]+)"#), row)
                        .and_then(|s| size(s, None));
                    let url = first(rx!(r#"data-link="(https?://[^"]+/d/[^"]+)""#), row)
                        .ok_or(Error::Protocol)?;
                    self.add(Entry::new(join(u, url)?).with_name(name).with_size(bytes));
                }
                Ok(())
            }
            _ => Err(Error::Unsupported),
        }
    }

    fn deposit(&mut self, u: &Url) -> Result<()> {
        let key = first(rx!(r"/folders/(.+)"), u.path()).ok_or(Error::InvalidUrl)?;
        let mut url = join(u, &format!("https://depositfiles.com/de/folders/{key}"))?;
        let body = self.get(&url)?.body;
        self.package = title(rx!(r"Dateien festlegen\s*:\s*<b>([^<]+)"), &body);
        let pages = max_page(rx!(r"\?page=([0-9]+)"), &body);
        for page in 1..=pages.min(self.options.max_pages) {
            url.set_query(Some(&format!("page={page}&format=text")));
            for m in rx!(r#"https?://[^/\s"]+/files/[a-z0-9]+"#).find_iter(&self.get(&url)?.body) {
                self.add(Entry::new(join(u, m.as_str())?));
                if self.full() {
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    fn data_hu(&mut self, mut p: Page) -> Result<()> {
        self.package = title(rx!(r#"id="main_big_content">\s*<h1>([^<]+)"#), &p.body);
        for n in 1..=self.options.max_pages {
            if rx!(r"error alert alert-danger|Sajnos ez a megosztás már megszűnt").is_match(&p.body)
            {
                return Err(Error::NotFound);
            }
            if rx!("mappa_pass|Hibás jelszó|Kérlek add meg a jelszót").is_match(&p.body) {
                return Err(Error::PasswordRequired);
            }
            for m in rx!(r#"https?://[^/\s"]+/(?:get/[0-9]+/[^<>"'\s]+|dir/[a-z0-9]+)"#)
                .find_iter(&p.body)
            {
                let url = join(&p.url, m.as_str())?;
                if url.path() != p.url.path() {
                    self.add(Entry::new(url));
                }
                if self.full() {
                    return Ok(());
                }
            }
            let Some(next) = first(
                rx!(r#"class="next_page_link" href="(\?page=[0-9]+)""#),
                &p.body,
            ) else {
                break;
            };
            if n == self.options.max_pages || next != format!("?page={}", n + 1) {
                break;
            }
            p = self.get(&join(&p.url, next)?)?;
        }
        if self.items.is_empty() {
            return Err(Error::Protocol);
        }
        Ok(())
    }

    fn baseshare(&mut self, mut p: Page) -> Result<()> {
        if p.url.path().contains("/mixtapes/embed/") {
            let path =
                first(rx!(r"([\w-]+/mixtapes/[^/]+/[0-9]+/)"), &p.body).ok_or(Error::NotFound)?;
            p = self.get(&join(&p.url, &format!("/{path}"))?)?;
        }
        let artist = first(rx!(r"^/([\w-]+)/mixtapes/"), p.url.path()).ok_or(Error::NotFound)?;
        if let (Some(a), Some(b)) = (
            title(rx!("<h1>([^<]+)"), &p.body),
            title(rx!("<h2>([^<]+)"), &p.body),
        ) {
            self.package = Some(format!("{a} - {b}"));
        }
        let slug = |s: &str| {
            let prepared = s
                .to_lowercase()
                .replace('ü', "u")
                .replace('ä', "a")
                .replace('ö', "o");
            rx!("[^a-z0-9]+")
                .replace_all(&prepared, "-")
                .trim_matches('-')
                .to_owned()
        };
        let songs = rx!(
            r"updateSong\(\s*'\s*https?://baseshare\.com/uploads[^']+\.mp3'\s*,\s*'/uploads/waves/[^']+\.png'\s*,\s*'([^']+)'\s*,\s*'([^']+)'\s*,\s*([0-9]+)"
        );
        for c in songs.captures_iter(&p.body).take(self.options.max_items) {
            let (_, [a, b, key]) = c.extract();
            let url = join(
                &p.url,
                &format!(
                    "https://baseshare.com/{artist}/songs/{}-{}/{key}/",
                    slug(a),
                    slug(b)
                ),
            )?;
            self.add(Entry::new(url).with_name(Some(format!(
                "{} - {}.mp3",
                decode(a.trim()),
                decode(b.trim())
            ))));
        }
        Ok(())
    }

    fn adrive(&mut self, u: &Url) -> Result<()> {
        let path = param(u, "path");
        let nested = path.is_some()
            && u.host_str()
                .is_some_and(|h| rx!(r"^www[0-9]+\.").is_match(h));
        let root = if nested {
            join(u, &format!("https://www.adrive.com{}", u.path()))?
        } else {
            u.clone()
        };
        let mut p = self.get(&root)?;
        if let Some(src) = first(
            rx!(r#"<iframe[^>]*src="(https?://\w+\.adrive\.com/public/[^"]+\.html)""#),
            &p.body,
        ) {
            let mut frame = join(u, src)?;
            frame.set_scheme("https").map_err(|()| Error::Protocol)?;
            if nested {
                frame.set_path(u.path());
                frame.set_query(u.query());
            }
            p = self.get(&frame)?;
        }
        if p.downloadable || p.body.contains("id=\"startdownload\"") {
            self.add(Entry::new(p.url));
            return Ok(());
        }
        if p.body.contains("noFiles") {
            return Err(Error::Empty);
        }
        if !p.body.contains("<table") {
            return Err(Error::NotFound);
        }
        let dir = path.or_else(|| {
            first(
                rx!(r#"class="top">\s*<a href="/public/[^"]+\?path=([^&"]+)"#),
                &p.body,
            )
            .map(unescape)
        });
        for m in rx!("<tr[^>]*>.*?</tr>").find_iter(&p.body) {
            let row = m.as_str();
            if let Some(url) = first(rx!(r#""(/public/[a-z0-9]+\?path=[^"]+)""#), row) {
                self.add(Entry::new(join(&p.url, url)?).with_subdir(dir.clone()));
            } else if let Some(c) = rx!(r#"href="(https?://download[^"]+)">([^<]+)"#).captures(row)
            {
                let (_, [url, name]) = c.extract();
                let bytes = first(rx!(r#"class="size">([^<]+)"#), row).and_then(|v| size(v, None));
                self.add(
                    Entry::new(join(u, url)?)
                        .with_subdir(dir.clone())
                        .with_name(Some(decode(name)))
                        .with_size(bytes),
                );
            }
            if self.full() {
                break;
            }
        }
        Ok(())
    }
}
