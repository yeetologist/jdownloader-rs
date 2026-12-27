use super::{
    Crawler, Entry, Error, HeaderMap, HeaderValue, Result, Url, Value, field, first, header, join,
    json, leaf, list, number, query, referer_headers, required, rx, url,
};
impl Crawler<'_> {
    pub(super) fn vidsrc(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        let api = join(&p.url, required(rx!(r#"data-api="([^"]+)""#), &p.body)?)?;
        let src = json(&self.get(&api)?.body)?;
        let landing = self.get(&join(&api, field(&src["src"])?)?)?;
        let cfg = json(required(
            rx!(r"window\.CFG\s*=\s*(\{.*?\});\s*</script>"),
            &landing.body,
        )?)?;
        if cfg["isTvIndex"] == true {
            let meta = json(
                &self
                    .get(&join(&landing.url, field(&cfg["metaApi"])?)?)?
                    .body,
            )?;
            let data = &meta["data"];
            self.title = Some(field(&data["title"])?.to_owned());
            let id = query(&api, "id").ok_or(Error::Protocol)?;
            let kind = if id.starts_with("tt") { "imdb" } else { "tmdb" };
            for (season, episodes) in data["eps"].as_object().ok_or(Error::Protocol)? {
                for ep in list(episodes)? {
                    let mut link = join(&p.url, "/embed/tv")?;
                    link.query_pairs_mut()
                        .append_pair(kind, &id)
                        .append_pair("season", season)
                        .append_pair("episode", &number(ep)?.to_string());
                    self.push(Entry::new(link));
                    if self.full() {
                        return Ok(());
                    }
                }
            }
            return Ok(());
        }
        let origin = join(&landing.url, "/")?;
        let mut headers = referer_headers(&origin);
        let player = self.request(&join(&origin, field(&cfg["playerUrl"])?)?, &headers, None)?;
        let config = json(required(
            rx!(r"window\.CONFIG\s*=\s*(\{.*?\});\s*</script>"),
            &player.body,
        )?)?;
        let token = field(&config["apiToken"]).map_err(|_| Error::CaptchaRequired)?;
        let mut target = if let Ok(path) = field(&config["api"]) {
            join(&origin, path)?
        } else {
            let mut link = join(&origin, field(&config["streamBase"])?)?;
            link.query_pairs_mut()
                .append_pair("season", &number(&config["season"])?.to_string())
                .append_pair("episode", &number(&config["episode"])?.to_string())
                .append_key_only("stream_urls");
            link
        };
        target.query_pairs_mut().append_pair("api_token", token);
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_str(origin.as_str().trim_end_matches('/'))
                .map_err(|_| Error::Protocol)?,
        );
        let reply = json(&self.request(&target, &headers, None)?.body)?;
        if number(&reply["status_code"])? != 200 {
            return Err(Error::Protocol);
        }
        let data = &reply["data"];
        let mut name = field(&data["title"])?.to_owned();
        if let (Ok(s), Ok(e)) = (number(&data["season"]), number(&data["episode"])) {
            name = format!("{name} S{s:02}E{e:02}");
        }
        self.title = Some(name.clone());
        for sub in list(&reply["default_subs"]).unwrap_or_default() {
            let link = url(field(&sub["url"])?)?;
            let filename = format!("{name}.{}", leaf(&link));
            self.push(Entry::new(link).with_name(Some(filename)));
        }
        if let Ok(v) = field(&data["backdrop"]) {
            self.add(v)?;
        }
        if self.items.is_empty() {
            return Err(Error::Unsupported);
        }
        Ok(())
    }
    pub(super) fn show(&mut self, u: &Url) -> Result<()> {
        let mut parts = u.fragment().ok_or(Error::InvalidUrl)?.split('/').skip(1);
        let id = parts.next().ok_or(Error::InvalidUrl)?;
        let slug = parts.next().ok_or(Error::InvalidUrl)?;
        let season = parts.next();
        let target = parts.next();
        self.get(u)?;
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        let body = r#"{"action":"login","email":"","password":"","facebookParams":"","mobile":false,"hls":true,"flash":true,"isIframe":false}"#;
        let login = url("https://www.vvvvid.it/user/login")?;
        let data = json(&self.request(&login, &headers, Some(body.to_owned()))?.body)?;
        let conn = field(&data["conn_id"]).map_err(|_| Error::AccountRequired)?;
        let endpoint = |path: &str| -> Result<Url> {
            let mut v = join(&login, &format!("/vvvvid/ondemand/{id}/{path}"))?;
            v.query_pairs_mut().append_pair("conn_id", conn);
            Ok(v)
        };
        let season = if let Some(v) = season {
            v.to_owned()
        } else {
            let seasons = json(&self.get(&endpoint("seasons/")?)?.body)?;
            number(&seasons["data"][0]["season_id"])
                .or_else(|_| {
                    id.parse::<u64>()
                        .ok()
                        .and_then(|n| n.checked_sub(10))
                        .ok_or(Error::Protocol)
                })?
                .to_string()
        };
        let info = json(&self.get(&endpoint("info/")?)?.body)?;
        self.title = Some(field(&info["data"]["title"]).unwrap_or(slug).to_owned());
        let episodes = json(&self.get(&endpoint(&format!("season/{season}"))?)?.body)?;
        let mut error = None;
        for ep in list(&episodes["data"])? {
            if ep["source_type"] != "video"
                || target.is_some_and(|t| number(&ep["video_id"]).ok() != t.parse().ok())
            {
                continue;
            }
            let Ok(raw) = field(&ep["embed_info"]) else {
                error = Some(Error::AccountRequired);
                continue;
            };
            let Ok(link) = url(raw) else {
                error = Some(Error::Unsupported);
                continue;
            };
            let name = format!(
                "{}_S{:02}E{:02}_{}.mp4",
                field(&ep["show_title"])?,
                number(&ep["season_number"])?,
                number(&ep["number"])?,
                field(&ep["title"])?
            );
            self.push(Entry::new(link).with_name(Some(name)));
        }
        error.map_or(Ok(()), Err)
    }
    pub(super) fn viva(&mut self, u: &Url) -> Result<()> {
        let page = self.get(u)?;
        let s = &page.body;
        if let Some(id) = first(rx!(r#"MTVN\.Player\.vevoVideoId\s*=\s*"([a-z0-9]+)""#), s) {
            return self.add(&format!("http://www.vevo.com/watch/{id}"));
        }
        if let Some(raw) = first(rx!(r"var triforceManifestFeed\s*=\s*(\{.*?\})\s+"), s) {
            let manifest = json(raw)?;
            if let Some(zones) = manifest["manifest"]["zones"].as_object() {
                for zone in zones.values() {
                    if let Ok(v) = field(&zone["feed"]) {
                        self.add(v)?;
                    }
                }
            }
        }
        let Some(raw) = first(rx!(r"window\.__DATA__\s*=\s*(\{.*?\});"), s) else {
            return if s.contains("mgid:") {
                Err(Error::Unsupported)
            } else if self.items.is_empty() {
                Err(Error::NotFound)
            } else {
                Ok(())
            };
        };
        let data = json(raw)?;
        let mut stack = vec![&data];
        let mut count = 0;
        while let Some(v) = stack.pop() {
            if self.full() || count >= self.options.max_pages {
                break;
            }
            if v["type"] == "VideoPlayer" {
                self.feed(u, &v["props"])?;
                count += 1;
            } else if let Some(map) = v.as_object() {
                stack.extend(map.values().rev());
            } else if let Some(rows) = v.as_array() {
                stack.extend(rows.iter().rev());
            }
        }
        if self.items.is_empty() {
            return Err(Error::NotFound);
        }
        Ok(())
    }
    fn feed(&mut self, u: &Url, props: &Value) -> Result<()> {
        let uri = field(&props["media"]["video"]["config"]["uri"])?;
        let mut api = url("https://media.mtvnservices.com/pmt/e1/access/index.html")?;
        api.query_pairs_mut()
            .append_pair("uri", uri)
            .append_pair("configtype", "edge")
            .append_pair("ref", u.as_str());
        let data = json(&self.get(&api)?.body)?;
        let feed = &data["feed"];
        let name = field(&feed["title"])?;
        self.title = Some(name.to_owned());
        let mut base = name.to_owned();
        if let Ok(raw) = field(&props["schema"]) {
            let schema = json(raw)?;
            if let (Ok(s), Ok(e)) = (
                number(&schema["partOfSeason"]["seasonNumber"]),
                number(&schema["episodeNumber"]),
            ) {
                base = field(&schema["partOfSeries"]["name"]).map_or_else(
                    |_| format!("{name}_S{s:02}E{e:02}"),
                    |show| format!("{show}_S{s:02}E{e:02} - {name}"),
                );
            }
        }
        if let Ok(v) = field(&feed["image"]["url"]) {
            self.named(v, &format!("{name}_thumbnail.jpg"))?;
        }
        let parts = list(&feed["items"])?;
        for (i, part) in parts.iter().take(self.options.max_pages).enumerate() {
            if self.full() {
                break;
            }
            let mut link = url(field(&part["group"]["content"])?)?;
            let pairs: Vec<_> = link
                .query_pairs()
                .filter(|(k, _)| {
                    !matches!(
                        k.as_ref(),
                        "acceptMethods" | "device" | "tveprovider" | "format"
                    )
                })
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect();
            link.query_pairs_mut()
                .clear()
                .extend_pairs(pairs)
                .append_pair("acceptMethods", "hls")
                .append_pair("tveprovider", "null")
                .append_pair("format", "json");
            let media = json(&self.get(&link)?.body)?;
            let file = if parts.len() > 1 {
                format!("{base}_pt_{:02}", i + 1)
            } else {
                base.clone()
            };
            for item in list(&media["package"]["video"]["item"])? {
                for r in list(&item["rendition"])? {
                    if !field(&r["method"])?.eq_ignore_ascii_case("hls") {
                        return Err(Error::Unsupported);
                    }
                    self.named(field(&r["src"])?, &format!("{file}.mp4"))?;
                }
                for t in list(&item["transcript"]).unwrap_or_default() {
                    if t["kind"] == "captions" {
                        for f in list(&t["typographic"])? {
                            if f["format"] == "vtt" {
                                self.named(field(&f["src"])?, &format!("{file}.vtt"))?;
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
    fn named(&mut self, raw: &str, name: &str) -> Result<()> {
        self.push(
            Entry::new(url(raw)?)
                .with_name(Some(name.to_owned()))
                .with_package(self.title.clone())
                .with_subdir(self.title.clone()),
        );
        Ok(())
    }
}
