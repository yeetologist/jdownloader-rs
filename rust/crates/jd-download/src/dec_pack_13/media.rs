use super::{
    Crawler, Entry, Error, Page, Result, Url, Value, decode, field, first, json, leaf, now,
    required, rows, rx, title, url, values,
};

impl Crawler<'_> {
    pub(super) fn rokfin(&mut self, u: &Url) -> Result<()> {
        let v = self.data(&url(&format!(
            "https://prod-api-v2.production.rokfin.com/api/v2/public{}",
            u.path()
        ))?)?;
        let (name, source, premium) = if u.path().starts_with("/post/") {
            let content = &v["content"];
            if !rx!(r"^(?:video|audio)$").is_match(field(&content["contentType"])?) {
                return Err(Error::Empty);
            }
            (
                &content["contentTitle"],
                &content["contentUrl"],
                &v["premiumPlan"],
            )
        } else {
            (&v["title"], &v["vodUrl"], &v["premium"])
        };
        if premium == true || premium == 1 || premium == "true" || premium == "1" {
            return Err(Error::AccountRequired);
        }
        let name = field(name)?;
        let raw = field(source)?;
        if raw.eq_ignore_ascii_case("fake.m3u8") {
            return Err(Error::Protocol);
        }
        if raw.contains(".mp4") {
            self.named(raw, format!("{name}.mp4"))
        } else {
            self.title = Some(name.to_owned());
            self.add(raw)
        }
    }
    pub(super) fn rutube(&mut self, u: &Url) -> Result<()> {
        let id = leaf(u).trim_end_matches(".html");
        let mut api = url(&format!("https://rutube.ru/api/play/options/{id}/"))?;
        if rx!(r"^[a-f0-9]{32}$").is_match(id) {
            api.query_pairs_mut()
                .append_pair("no_404", "true")
                .append_pair("referer", u.as_str())
                .extend_pairs([
                    ("pver", "v2"),
                    ("client", "wdp"),
                    ("mq", "all"),
                    ("av1", "1"),
                    ("ac_client", "web"),
                    ("ver", "2.117.0"),
                    ("ad_ver", "v2"),
                    ("cvid", ""),
                    ("ac_request_id", ""),
                ]);
        } else {
            api.query_pairs_mut()
                .extend_pairs([
                    ("format", "json"),
                    ("no_404", "true"),
                    ("sqr4374_compat", "1"),
                    ("referer", u.as_str()),
                ])
                .append_pair("_t", &now().to_string());
        }
        if let Some((_, key)) = u.query_pairs().find(|(k, _)| k == "p") {
            api.query_pairs_mut().append_pair("p", &key);
        }
        let data = self.data(&api)?;
        if data["has_video"] == false {
            return Err(Error::NotFound);
        }
        if data["detail"]["type"] == "blocking_rule" {
            return Err(Error::Restricted);
        }
        if field(&data["effective_video"]).is_err() {
            return Err(Error::NotFound);
        }
        let streams = &data["video_balancer"];
        self.title = data["title"].as_str().map(str::to_owned);
        self.add(
            field(&streams["m3u8"])
                .or_else(|_| field(&streams["default"]))
                .map_err(|_| Error::Unsupported)?,
        )
    }
    pub(super) fn rumble(&mut self, u: &Url) -> Result<()> {
        let page;
        let id = if u.path().starts_with("/embedJS/") {
            leaf(u)
        } else {
            page = self.get(u)?;
            first(rx!(r#""video":\s*"([a-z0-9]+)""#), &page.body).ok_or(Error::NotFound)?
        };
        let root = self.data(&url(&format!("https://rumble.com/embedJS/u3/?request=video&ver=2&v={id}&ext=%7B%22ad_count%22%3Anull%7D&ad_wt=0"))?)?;
        let mut name = decode(field(&root["title"]).unwrap_or(id).trim());
        if let Ok(author) = field(&root["author"]["name"]) {
            name = format!("{author} - {name}");
        }
        if let Some(date) = root["pubDate"]
            .as_str()
            .and_then(|s| first(rx!(r"^(\d{4}-\d\d-\d\d)"), s))
        {
            name = format!("{date}_{name}");
        }
        self.title = Some(name.clone());
        for format in ["mp4", "webm", "tar"] {
            let group = &root["ua"][format];
            let variants = match group {
                Value::Array(a) => a.iter().collect::<Vec<_>>(),
                Value::Object(o) if o.contains_key("meta") => vec![group],
                Value::Object(o) => o.values().collect(),
                _ => continue,
            };
            for item in variants {
                let meta = &item["meta"];
                let h = meta["h"]
                    .as_u64()
                    .or_else(|| root["h"].as_u64())
                    .ok_or(Error::Protocol)?;
                let mut v = url(field(&item["url"])?)?;
                let bytes = meta["size"].as_u64();
                if format == "tar" {
                    self.push(
                        Entry::new(v.clone())
                            .with_name(Some(format!("{name}_{h}_hls.mp4")))
                            .with_size(bytes),
                    );
                    v.set_query(None);
                }
                self.push(
                    Entry::new(v)
                        .with_name(Some(format!("{name}_{h}.{format}")))
                        .with_size(bytes),
                );
            }
            if format == "mp4" && !self.items.is_empty() {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn rtl(&mut self, p: &Page) -> Result<()> {
        self.title = title(&p.body);
        if let Some(v) = first(rx!(r#""contentUrl":\s*"(https?://[^"]+)"#), &p.body) {
            return self.add(v);
        }
        let id = required(rx!(r"/video/(\d+)"), p.url.path())?;
        let s = self
            .get(&url(&format!(
                "https://www.rtl.be/videos/vpo_video.asmx?action=getinfos&id={id}"
            ))?)?
            .body;
        if self.title.is_none() {
            self.title = title(&s);
        }
        for c in
            rx!(r"<URL(?:_MP4)?>\s*(https?://[^<]+?\.(mp3|mp4|f4m)[^<]*?)\s*<").captures_iter(&s)
        {
            let name = self.title.as_ref().map(|t| format!("{t}.{}", &c[2]));
            self.push(Entry::new(url(&c[1])?).with_name(name));
        }
        if let Some(v) = first(rx!(r"<URL_UNICORN>\s*(https?://[^<]+)"), &s) {
            self.add(v)?;
        }
        Ok(())
    }
    pub(super) fn radio(&mut self, p: &Page) -> Result<()> {
        let s = &p.body;
        let name = first(rx!(r#"property="og:title"\s*content="([^"]+)""#), s)
            .or_else(|| first(rx!(r"/(.+)-\d+$"), p.url.path()))
            .map(decode)
            .ok_or(Error::Protocol)?;
        self.title = Some(name.clone());
        for id in values(rx!(r"https?://prehravac\.rozhlas\.cz/audio/(\d+)"), s) {
            self.named(
                &format!("https://media.rozhlas.cz/_audio/{id}.mp3"),
                format!("{name}.mp3"),
            )?;
        }
        for block in values(rx!(r"(<li><div part=.*?</div></li>)"), s) {
            let n = required(rx!(r#"part="(\d+)""#), block)?;
            let t = decode(required(rx!(r#"title="([^"]+)""#), block)?);
            if let Some(v) = first(rx!(r#"href="(https?://[^"]+\.mp3[^"]*)""#), block) {
                self.named(v, format!("{n}.{t}.mp3"))?;
            } else {
                let hash = required(rx!(r"https?://cros\d+://([a-f0-9-]+)"), block)?;
                self.named(
                    &format!("https://croaod.cz/stream/{hash}.m4a/chunklist.m3u8"),
                    format!("{n}.{t}.m4a"),
                )?;
            }
        }
        if let Some(raw) = first(rx!(r"data-player='(\{.*?\})'"), s) {
            let v = json(&decode(raw))?;
            for track in rows(&v["data"]["playlist"]) {
                let t = field(&track["title"])?;
                let links = rows(&track["audioLinks"])
                    .filter_map(|a| a["url"].as_str())
                    .filter(|v| !rx!(r"\.mpd$").is_match(v))
                    .collect::<Vec<_>>();
                for (i, v) in links.iter().enumerate() {
                    let ext = if v.contains(".m3u8") { "m4a" } else { "mp3" };
                    let suffix = if links.len() > 1 {
                        format!("_{}", i + 1)
                    } else {
                        String::new()
                    };
                    self.named(v, format!("{t}{suffix}.{ext}"))?;
                }
            }
        }
        if let Some(v) = first(
            rx!(
                r#""(https?://dvojka\.rozhlas\.cz/sites/default/files/audios/[a-f0-9]+\.mp3[^"]*)""#
            ),
            s,
        ) {
            self.named(v, format!("{name}.mp3"))?;
        }
        Ok(())
    }
}
