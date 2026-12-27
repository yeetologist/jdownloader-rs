use super::{
    Crawler, Entry, Error, HeaderMap, HeaderValue, Page, Result, Url, decode, extract_href_urls,
    extract_plaintext_urls, first, header, json, leaf, required, rows, rx, site_host, size, url,
    values,
};
impl Crawler<'_> {
    pub(super) fn rom(&mut self, p: &Page) -> Result<()> {
        if rx!(r"404 - Page got lost|This is a ESA protected rom|Administrators only")
            .is_match(&p.body)
        {
            return Err(Error::NotFound);
        }
        let name = first(rx!(r#"<h1 [^>]*itemprop="name"[^>]*>([^<]+)"#), &p.body).map_or_else(
            || p.url.path().trim_start_matches("/rom/").replace('-', " "),
            decode,
        );
        self.title = Some(name.clone());
        for v in extract_href_urls(&p.body, &p.url)
            .into_iter()
            .filter(|v| rx!(r"^/roms/(?:file|download)/").is_match(v.path()))
            .take(self.options.max_pages)
        {
            if self.full() {
                break;
            }
            let part = self.get(&v)?;
            let mut count = 0;
            for c in
                rx!(r#"<a href="(https?://dl\.[^/]+/files/guest/[^"]+)">([^<]*) - \((\d+[^)]+)\)"#)
                    .captures_iter(&part.body)
            {
                count += 1;
                self.push(
                    Entry::new(url(&c[1])?)
                        .with_name(Some(format!("{name}_{count}_{}", decode(c[2].trim()))))
                        .with_size(size(&c[3], None))
                        .with_referer(Some(part.url.clone())),
                );
            }
            if count == 0 {
                let bytes = first(rx!(r"Filesize\s*</strong></td>\s*<td>([^<]+)"), &part.body)
                    .and_then(|s| size(s, None));
                self.push(
                    Entry::new(part.url)
                        .with_name(Some(format!("{name}_1")))
                        .with_size(bytes)
                        .with_referer(Some(p.url.clone())),
                );
            }
        }
        Ok(())
    }
    pub(super) fn gallery(&mut self, p: &Page) -> Result<()> {
        let slug = required(rx!(r"/galleries/([a-z0-9-]+)-\d+\.html"), p.url.path())?;
        self.title = Some(slug.replace('-', " "));
        for v in values(
            rx!(r#"class="download-img-btn"[^<]*?data-url="(https?://[^"]+)"#),
            &p.body,
        ) {
            self.add(v)?;
        }
        Ok(())
    }
    pub(super) fn model(&mut self, u: &Url) -> Result<()> {
        let id = required(rx!(r"([a-f0-9]{32})(?:/embed)?$"), u.path())?;
        let p = self.get(&url(&format!("https://sketchfab.com/models/{id}/embed?autostart=1&internal=1&tracking=0&ui_ar=0&ui_infos=0&ui_snapshots=1&ui_stop=0&ui_theatre=1&ui_watermark=0"))?)?;
        let name =
            decode(first(rx!(r#"class="model-name__label"[^>]*>([^<]+)"#), &p.body).unwrap_or(id));
        self.title = Some(name.clone());
        if let Some(v) = first(rx!(r#"(https?://[^#;"'<>\s]+file\.osgjs\.gz)"#), &p.body) {
            self.named(v, format!("{name}_file.osgjs"))?;
            self.named(
                &v.replace("file.osgjs.gz", "model_file.bin.gz"),
                format!("{name}_model_file.bin"),
            )?;
        }
        if let Some(raw) = first(
            rx!(r#"id\s*=\s*"js-dom-data-prefetched-data"[^>]*><!--(.*?)-->"#),
            &p.body,
        ) {
            for v in extract_plaintext_urls(&decode(raw).replace("\\/", "/"), None) {
                if rx!(r"\.(?:binz|bin\.gz|png|jpe?g|zip)$").is_match(v.as_str()) {
                    self.push(Entry::new(v));
                }
            }
        }
        Ok(())
    }
    pub(super) fn wallpapers(&mut self, p: &Page) -> Result<()> {
        let name = decode(required(
            rx!(
                r#"(?:property="og:title"|name="title")\s+content="([^"]+) Wallpaper(?: @ Skins\.be)?""#
            ),
            &p.body,
        )?);
        self.title = Some(format!("{name} Wallpapers"));
        let mut parts = p.url.path().trim_matches('/').split('/');
        let author = parts.next().ok_or(Error::Protocol)?;
        let id = parts.next().ok_or(Error::Protocol)?;
        for v in extract_plaintext_urls(&p.body, None) {
            if site_host(&v) == Some(self.site) && v.path().starts_with(&format!("/{author}/{id}/"))
            {
                let res = leaf(&v);
                self.named(
                    &format!("http://wallpapers.skins.be/{author}/{author}-{res}-{id}.jpg"),
                    format!("{name} - {res}.jpg"),
                )?;
            }
        }
        Ok(())
    }
    pub(super) fn slides(&mut self, p: &Page) -> Result<()> {
        let id = required(rx!(r"^/(\d+)/"), p.url.path())?;
        let token = required(rx!(r#"data-player-token="([^"]+)"#), &p.body)?;
        let host = required(
            rx!(r#"slideslive_on_the_fly_resized_slides_host":\s*"([a-z0-9.-]+)"#),
            &p.body,
        )?;
        self.title = Some(
            first(rx!(r#"twitter:title"\s+content="([^"]+)"#), &p.body)
                .map_or_else(|| leaf(&p.url).replace('-', " "), decode),
        );
        let mut player = url(&format!("https://slideslive.com/player/{id}"))?;
        player.query_pairs_mut().append_pair("player_token", token);
        let s = self.get(&player)?.body;
        let video = required(rx!(r"EXT-SL-VOD-VIDEO-ID:([\w-]+)"), &s)?;
        let service = required(rx!(r"EXT-SL-VOD-VIDEO-SERVICE-NAME:(\w+)"), &s)?;
        if service.eq_ignore_ascii_case("youtube") {
            self.add(&format!("https://www.youtube.com/watch?v={video}"))?;
        } else if service.eq_ignore_ascii_case("yoda") {
            let server = required(rx!(r#"EXT-SL-VOD-VIDEO-SERVERS:\[\s*"([a-z0-9.-]+)"#), &s)?;
            self.add(&format!("https://{server}/{video}/master.m3u8"))?;
        }
        if self.full() {
            return Ok(());
        }
        let mut headers = HeaderMap::new();
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://slideslive.com"),
        );
        headers.insert(header::ACCEPT, HeaderValue::from_static("application/json"));
        let mut names = Vec::new();
        if let Some(xml) = first(rx!(r"EXT-SL-VOD-SLIDES-XML-URL:(\S+)"), &s) {
            let page = self.request(&url(xml)?, &headers, None, true)?;
            names.extend(
                values(rx!(r"<slideName>([^<]+)</slideName>"), &page.body).map(str::to_owned),
            );
        }
        if names.is_empty() {
            let raw = required(rx!(r"EXT-SL-VOD-SLIDES-JSON-URL:(\S+)"), &s)?;
            let data = json(&self.request(&url(raw)?, &headers, None, true)?.body)?;
            names.extend(
                rows(&data["slides"])
                    .filter_map(|v| v["image"]["name"].as_str().map(str::to_owned)),
            );
        }
        for name in names {
            self.add(&format!(
                "https://{host}/{id}/slides/original/{name}.png?class=432"
            ))?;
        }
        Ok(())
    }
}
