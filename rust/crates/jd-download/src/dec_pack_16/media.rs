use super::{
    Crawler, Entry, Error, HashSet, Result, Url, b64, decode, extract_plaintext_urls, field, first,
    is_container, join, json, leaf, list, on_domain, query, referer_headers, required, rx, title,
    url, values,
};
fn frames(s: &str) -> impl Iterator<Item = &str> {
    values(rx!(r#"<iframe[^>]*\bsrc=["'](https?://[^"']+)"#), s)
}
impl Crawler<'_> {
    pub(super) fn mirrors(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        if !is_container(&p.url) {
            return Err(Error::NotFound);
        }
        let s = &p.body;
        if rx!(r">\s*Site is too crowded\s*<").is_match(s) {
            return Err(Error::RateLimited(None));
        }
        let name = title(s).unwrap_or_else(|| leaf(u).replace('-', " "));
        self.title = Some(rx!(r" - Titfap\.com$").replace_all(&name, "").into_owned());
        for v in frames(s) {
            self.add(v)?;
        }
        let old = self.items.is_empty();
        if let Some(v) = first(
            rx!(r#"<source type="application/x-mpegURL" src="(https?://[^"]+)"#),
            s,
        ) {
            self.push(
                Entry::new(url(v)?)
                    .with_name(self.title.clone())
                    .with_referer(Some(p.url.clone())),
            );
        }
        if old {
            for (i, id) in values(rx!(r"comment\((\d+)\)"), s)
                .take(self.options.max_pages)
                .enumerate()
            {
                if self.full() {
                    break;
                }
                let reply = self.ajax(
                    &p.url,
                    &format!(
                        "/ajax.php?page=video_play&thumb&theme=&video=&id={id}&server={}",
                        i + 1
                    ),
                    None,
                )?;
                if reply.contains("Site is too crowded") {
                    return Err(Error::RateLimited(None));
                }
                if let Some(v) = frames(&reply).next() {
                    self.add(v)?;
                }
            }
        }
        Ok(())
    }
    pub(super) fn playlist(&mut self, u: &Url) -> Result<()> {
        let playlist = first(rx!(r"^/playlists/(\d+-[^/]+)/"), u.path());
        let mut next = u.clone();
        if let Some(slug) = playlist {
            self.title = slug.split_once('-').map(|(_, s)| s.to_owned());
            next = url(&format!("https://pornxs.com/playlists/{slug}/"))?;
        } else if let Some(id) = query(u, "id") {
            next = join(u, &format!("/{id}"))?;
        }
        let mut seen = HashSet::new();
        let mut total = 9;
        for i in 0..self.options.max_pages {
            let p = self.get(&next)?;
            let s = &p.body;
            if i == 0 {
                total = first(rx!(r"<em>total</em>\s*(\d+) video"), s)
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(9);
            }
            if let Some(id) = first(rx!(r"currentVideoId\s*=\s*(\d+)"), s)
                && !seen.insert(id.to_owned())
            {
                break;
            }
            let name = title(s).unwrap_or_else(|| next.to_string());
            if playlist.is_none() {
                self.title = Some(name.clone());
            }
            if let Some(v) = extract_plaintext_urls(s, None)
                .into_iter()
                .find(|v| {
                    v.host_str().is_some_and(|h| on_domain(h, "filearn.com"))
                        && v.path().starts_with("/files/get/")
                })
                .or_else(|| {
                    first(
                        rx!(r#"<div class="video-actions">\s*<a href="(https?://[^"]+)"#),
                        s,
                    )
                    .and_then(|v| url(v).ok())
                })
            {
                self.push(Entry::new(v).with_name(Some(name)));
            }
            if self.full() || i + 1 >= total || playlist.is_none() {
                break;
            }
            let Some(path) = first(
                rx!(
                    r#"<a href="(/playlists/[^/"]+/[^/"]+\.html)".*?class="title single">watch next"#
                ),
                s,
            ) else {
                break;
            };
            next = join(&p.url, path)?;
        }
        Err(Error::Unsupported)
    }
    pub(super) fn basic(&mut self, u: &Url) -> Result<()> {
        let data = json(
            &self
                .get(&url(&format!("https://vidbasic.top{}?json", u.path()))?)?
                .body,
        )?;
        if data == serde_json::json!([]) {
            let page = self.get(u)?;
            return Err(if page.body.contains("key=") {
                Error::Unsupported
            } else {
                Error::Protocol
            });
        }
        let map = data.as_object().ok_or(Error::Protocol)?;
        if map.is_empty() {
            return Err(Error::NotFound);
        }
        for value in map.values() {
            self.add(field(value)?)?;
        }
        Ok(())
    }
    pub(super) fn cloud(&mut self, u: &Url) -> Result<()> {
        let mut start = u.clone();
        let v2 = u.path().contains("/v2/");
        if v2 {
            start.query_pairs_mut().append_pair("_debug", "true");
        }
        let p = self.get(&start)?;
        let s = &p.body;
        if s.contains("/file-not-found.jpg") {
            return Err(Error::NotFound);
        }
        let mut path = format!("getSources?id={}", leaf(u));
        if !v2 {
            let key = first(rx!(r#"["']([a-z0-9]{48})["']"#), s)
                .or_else(|| first(rx!(r":\s*([a-z0-9]{48})\s*-"), s))
                .map_or_else(
                    || values(rx!(r#"\w\s*:\s*"([a-z0-9]{16})"#), s).collect(),
                    str::to_owned,
                );
            if key.len() != 48 {
                return Err(Error::Protocol);
            }
            path.push_str("&_k=");
            path.push_str(&key);
        }
        let data = json(&self.ajax(&p.url, &path, None)?)?;
        if data["encrypted"] != true {
            for row in list(&data["sources"])? {
                self.push(Entry::new(url(field(&row["file"])?)?).with_referer(Some(join(u, "/")?)));
            }
        }
        for row in list(&data["tracks"]).unwrap_or_default() {
            if field(&row["kind"])?.eq_ignore_ascii_case("captions") {
                self.add(field(&row["file"])?)?;
            }
        }
        if self.items.is_empty() && data["encrypted"] == true {
            return Err(Error::Unsupported);
        }
        Ok(())
    }
    pub(super) fn viet(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        let s = &p.body;
        let name = title(s).unwrap_or_else(|| leaf(u).replace('-', " "));
        self.title = Some(
            rx!(r"\s*-\s*Viet69\s*$")
                .replace_all(&name, "")
                .into_owned(),
        );
        let kind = required(
            rx!(r#"class\s*=\s*"movieLoader"[^>]*data-type\s*=\s*"([^"]*)""#),
            s,
        )?;
        for id in values(rx!(r#"data-video="([^"]+)"#), s).take(self.options.max_pages) {
            if self.full() {
                break;
            }
            let data = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("movie_id", id)
                .append_pair("type", kind)
                .append_pair("index", "1")
                .finish();
            let body = self
                .ajax(&p.url, "/get.video.php", Some(data))?
                .replace("\\/", "/");
            let files = rx!(r#"(?:"file"|file)\s*:\s*["']([^'"]+)["']"#);
            for v in values(files, &body).chain(frames(&body).filter(|_| !files.is_match(&body))) {
                self.push(
                    Entry::new(url(v)?)
                        .with_name(self.title.clone())
                        .with_referer(Some(p.url.clone())),
                );
            }
        }
        Ok(())
    }
    pub(super) fn stream(&mut self, u: &Url) -> Result<()> {
        if u.host_str() == Some("embed.wcostream.com") {
            return self.embed(u);
        }
        let p = self.get(u)?;
        let s = &p.body;
        self.title = first(rx!(r"<title>\s*([^<]+?)\s+\|\s+Watch"), s).map(decode);
        for v in values(
            rx!(r#"<li><a[^>]+href\s*=\s*"([^"]+)"[^>]+class\s*=\s*"[^"]*sonra"#),
            s,
        ) {
            self.push(Entry::new(join(&p.url, v)?));
        }
        let mut mirrors = Vec::new();
        for c in rx!(
            r#"var\s+\w+\s*=\s*"\s*";\s*var\s+\w+\s*=\s*\[([^\]]+)\][^>]+replace[^>]+?-\s*(\d+)"#
        )
        .captures_iter(s)
        {
            let offset = c[2].parse::<u32>().map_err(|_| Error::Protocol)?;
            let mut decoded = String::new();
            for v in values(rx!(r#""\s*([^"\s]+)\s*""#), &c[1]) {
                let n = b64(v)?
                    .chars()
                    .filter(char::is_ascii_digit)
                    .collect::<String>()
                    .parse::<u32>()
                    .map_err(|_| Error::Protocol)?;
                decoded.push(
                    n.checked_sub(offset)
                        .and_then(char::from_u32)
                        .ok_or(Error::Protocol)?,
                );
            }
            mirrors.push(required(rx!(r#"src\s*=\s*"([^"]+)"#), &decoded)?.to_owned());
        }
        mirrors.extend(
            values(
                rx!(r#"<meta[^>]+itemprop\s*=\s*"embedURL"[^>]+content="([^"]+)"#),
                s,
            )
            .map(str::to_owned),
        );
        let mut seen = HashSet::new();
        for v in mirrors
            .into_iter()
            .filter(|v| seen.insert(v.clone()))
            .take(self.options.max_pages)
        {
            if self.full() {
                break;
            }
            let base = join(&p.url, &v)?;
            let html = self.ajax(&p.url, &v, None)?;
            let service = required(rx!(r#"get\s*\(\s*"([^"]+)"\s*\)"#), &html)?;
            let data = json(&self.ajax(&base, service, None)?)?;
            let link = video(field(&data["cdn"])?, field(&data["enc"])?)?;
            self.push(Entry::new(link).with_name(self.title.as_ref().map(|t| format!("{t}.mp4"))));
        }
        Ok(())
    }
    fn embed(&mut self, u: &Url) -> Result<()> {
        let headers = referer_headers(&url("https://www.wcoforever.net/")?);
        let p = self.request(u, &headers, None)?;
        let path = first(rx!(r#"getJSON\(\s*"([^"]*getvidlink\.php[^"]*)""#), &p.body)
            .ok_or(Error::Unsupported)?;
        let data = json(&self.ajax(&p.url, path, None)?)?;
        let server = field(&data["server"])?;
        let name = query(u, "file").map_or_else(
            || format!("WCOStream_{}", query(u, "pid").unwrap_or_default()),
            |v| {
                rx!(r"\.[a-z0-9]{2,4}$")
                    .replace_all(v.rsplit('/').next().unwrap_or_default(), "")
                    .into_owned()
            },
        );
        self.title = Some(name.clone());
        for (k, label) in [("fhd", "FHD"), ("hd", "HD"), ("enc", "SD")] {
            if let Ok(id) = field(&data[k]) {
                self.push(
                    Entry::new(video(server, id)?)
                        .with_name(Some(format!("{name} [{label}].mp4")))
                        .with_referer(Some(join(u, "/")?)),
                );
            }
        }
        Ok(())
    }
}
fn video(server: &str, id: &str) -> Result<Url> {
    let mut link = join(&url(server)?, "/getvid")?;
    link.query_pairs_mut().append_pair("evid", id);
    Ok(link)
}
