use super::{
    Crawler, Entry, Error, HashSet, HeaderMap, Page, Result, Url, decode, first, is_container,
    join, leaf, required, rx, title, url, values,
};

impl Crawler<'_> {
    pub(super) fn short(&mut self, u: &Url) -> Result<()> {
        let p = self.request(u, &HeaderMap::new(), None, false)?;
        let link = p
            .location
            .filter(|v| self.site == "ign.com" || !v.host_str().is_some_and(|h| self.allowed(h)))
            .or_else(|| {
                first(
                    rx!(r#"the destination shown:\s*-<br\s*/?><a href=["'](https?://[^"'<>]+)"#),
                    &p.body,
                )
                .and_then(|raw| url(raw).ok())
            })
            .ok_or(Error::NotFound)?;
        if self.site == "hqmaturetube.com"
            && !link.host_str().is_some_and(|h| h.contains("hellporno"))
        {
            return Err(Error::NotFound);
        }
        self.push(Entry::new(link));
        Ok(())
    }
    pub(super) fn image(&mut self, p: &Page) -> Result<()> {
        if self.site == "imagecurl.com" {
            return self.add(required(
                rx!(r#"href=["'](https?://cdn\.imagecurl\.com/images/\w+\.[a-z]{2,4})["']"#),
                &p.body,
            )?);
        }
        let raw = required(
            rx!(r#"href=["']([^'"]+)['"]>\s*Link to full-size"#),
            &p.body,
        )?;
        let link = join(&p.url, raw)?;
        let ext = leaf(&link).rsplit_once('.').map_or("jpg", |(_, ext)| ext);
        let name = title(&p.body).map(|s| format!("{} {s}.{ext}", leaf(&p.url)));
        self.push(Entry::new(link).with_name(name));
        Ok(())
    }
    pub(super) fn hornoxe(&mut self, u: &Url) -> Result<()> {
        let p = self.request(u, &HeaderMap::new(), None, true)?;
        if let Some(target) = p.location {
            self.push(Entry::new(target));
            return Ok(());
        }
        if !is_container(&p.url) {
            self.push(Entry::new(p.url));
            return Ok(());
        }
        let b = &p.body;
        self.title = first(rx!(r#"og:title["']\s+content=["']([^"']+)"#), b)
            .map(decode)
            .or_else(|| title(b).map(|s| s.trim_end_matches(" - Hornoxe.com").to_owned()));
        if let Some(raw) = first(rx!(r#"["'](//(?:www\.)?youtube\.com/embed/[^"']+)"#), b) {
            return self.add(&format!("http:{raw}"));
        }
        if let Some(raw) = first(
            rx!(r#"(?:file":|src\s*=)\s*["'](https?://videos\.hornoxe\.com/[^"']+)"#),
            b,
        ) {
            let link = url(raw)?;
            let ext = leaf(&link).rsplit_once('.').map_or("mp4", |(_, e)| e);
            let name = self.title.as_ref().map(|s| format!("{s}.{ext}"));
            self.push(
                Entry::new(link)
                    .with_name(name)
                    .with_referer(Some(u.clone())),
            );
            return Ok(());
        }
        self.horn_pics(b, u);
        let mut seen = HashSet::new();
        for raw in values(
            rx!(r#"(?:page-numbers["']\s+href=["']([^"']*nggpage=\d+))"#),
            b,
        )
        .chain(values(rx!(r#"<a href=["']([^"']*/\d+/)["']>\d+"#), b))
        .filter(|raw| seen.insert(*raw))
        .take(self.options.max_pages - 1)
        {
            if self.full() {
                break;
            }
            let next = self.get(&join(&p.url, raw)?)?;
            self.horn_pics(&next.body, u);
        }
        Ok(())
    }
    fn horn_pics(&mut self, b: &str, u: &Url) {
        let pics = if u.path().contains("-gifdump") {
            rx!(r#"['"](https?://gifdumps\.hornoxe\.com/gifdump[^"'<>]+)"#)
        } else {
            rx!(r#"['"](https?://(?:www\.)?hornoxe\.com/wp-content/picdumps/[^"'<>]+)"#)
        };
        let re = if pics.is_match(b) {
            pics
        } else {
            rx!(r#"['"](https?://(?:www\.)?hornoxe\.com/wp-content/uploads/[^"'<>]+)"#)
        };
        for raw in values(re, b) {
            if !raw.contains("fliege.gif")
                && !raw.contains("/uploads/thumb")
                && let Ok(link) = url(raw)
            {
                self.push(Entry::new(link));
            }
            if self.full() {
                break;
            }
        }
    }
    pub(super) fn imagefap(&mut self, u: &Url) -> Result<()> {
        let root = "https://www.imagefap.com";
        if let Some(id) = first(rx!(r"^/photo/(\d+)"), u.path()) {
            return self.add(&format!("{root}/photo/{id}/"));
        }
        let org = first(rx!(r"^/organizer/(\d+)"), u.path());
        if org.is_none() && !u.query().is_some_and(|q| q.starts_with("userid=")) {
            return self.gallery(u);
        }
        if org.is_none() && !u.as_str().contains("&folderid=") {
            let p = self.get(u)?;
            for path in values(
                rx!(r"((?:usergallery|showfavorites)\.php\?userid=\d+&folderid=-?\d+)"),
                &decode(&p.body),
            ) {
                self.add(&format!("{root}/{path}"))?;
                if self.full() {
                    break;
                }
            }
            return Ok(());
        }
        let base = org.map_or_else(
            || format!("{root}{}&page=", &u[url::Position::BeforePath..]),
            |id| format!("{root}/organizer/{id}/?page="),
        );
        for page in 0..self.options.max_pages {
            let suffix = if page == 0 {
                String::new()
            } else {
                page.to_string()
            };
            let p = self.get(&url(&format!("{base}{suffix}"))?)?;
            let before = self.items.len();
            for path in values(rx!(r"(/gallery/\d+|/gallery\.php\?gid=\d+)"), &p.body) {
                self.add(&format!("{root}{path}"))?;
                if self.full() {
                    return Ok(());
                }
            }
            if self.items.len() == before {
                break;
            }
        }
        Ok(())
    }
    fn gallery(&mut self, u: &Url) -> Result<()> {
        let mut next = u.clone();
        let mut params = u
            .query_pairs()
            .into_owned()
            .filter(|(k, _)| k != "view" && k != "page")
            .collect::<Vec<_>>();
        params.push(("view".to_owned(), "2".to_owned()));
        next.set_query(None);
        next.query_pairs_mut()
            .extend_pairs(&params)
            .append_pair("page", "0");
        let p = self.get(&next)?;
        let b = &p.body;
        if p.url.path() == "/404.php"
            || b.contains("This gallery has been flagged")
            || b.contains("Could not find gallery")
        {
            return Err(Error::NotFound);
        }
        let id = first(rx!(r"(?:[?&]gid=|/(?:gallery|pictures)/)(\d+)"), u.as_str())
            .or_else(|| first(rx!(r#"galleryid_input["']\s*value\s*=\s*["'](\d+)"#), b))
            .ok_or(Error::NotFound)?;
        let author = first(rx!(r#"(?:Uploaded by |profile\.php\?user=)([^"<>]+)"#), b)
            .or_else(|| first(rx!(r">([^<]+)'s gallery<"), b))
            .map_or_else(|| "Anonymous".to_owned(), decode);
        let name = first(rx!(r#"itemprop=["']name["'][^>]*>([^<]+)"#), b)
            .map(decode)
            .or_else(|| title(b))
            .unwrap_or_else(|| id.to_owned());
        let prefix = format!("{author} - {name}");
        self.title = Some(format!("{prefix} - {id}"));
        let mut originals = HashSet::new();
        let mut max = 0;
        next = p.url;
        for page in 0..self.options.max_pages {
            next.set_query(None);
            next.query_pairs_mut()
                .extend_pairs(&params)
                .append_pair("page", &page.to_string());
            if !params.iter().any(|(k, _)| k == "gid") {
                next.query_pairs_mut().append_pair("gid", id);
            }
            let photos = self.get(&next)?;
            let before = self.items.len();
            for cap in rx!(r#"<span id=["']img_(\d+)_desc["']>.*?<font[^>]*><i>([^<>"]*)</i>"#)
                .captures_iter(&photos.body)
            {
                let photo = url(&format!("https://www.imagefap.com/photo/{}/", &cap[1]))?;
                if self.seen.contains(&photo) {
                    continue;
                }
                let order = self.items.len() + 1;
                let mut original = decode(cap[2].trim());
                if !originals.insert(original.clone()) || original.ends_with("..") {
                    original = format!("{}_{order:04}.jpg", original.trim_end_matches('.'));
                }
                self.push(
                    Entry::new(photo)
                        .with_name(Some(format!("{prefix} - {order:04} - {original}"))),
                );
                if self.full() {
                    return Ok(());
                }
            }
            max = max.max(
                values(rx!(r"page=(\d+)"), &photos.body)
                    .filter_map(|v| v.parse::<usize>().ok())
                    .max()
                    .unwrap_or_default(),
            );
            if page >= max || self.items.len() == before {
                break;
            }
        }
        Ok(())
    }
}
