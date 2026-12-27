use super::{
    CookieJar, Crawler, Entry, Error, HeaderMap, Page, Pattern, Result, Url, array, decode, field,
    first, join, json, leaf, lists::links, number, on_domain, parse_http_url, required, rx,
    site_host, size, url, values,
};

impl Crawler<'_> {
    pub(super) fn world(&mut self, p: &Page) -> Result<()> {
        let s = &p.body;
        if s.contains("This video isn't here right now") || s.contains("Video: No Video") {
            return Err(Error::NotFound);
        }
        if let Some(link) = links(p).find(|v| {
            v.host_str().is_some_and(|h| {
                on_domain(h, "youtube.com")
                    || on_domain(h, "youtu.be")
                    || on_domain(h, "youtube-nocookie.com")
            })
        }) {
            self.push(Entry::new(link));
            return Ok(());
        }
        for re in [
            rx!(r#"(https?://player\.vimeo\.com/video/[^<>"']+)"#),
            rx!(r"(https?://media\.mtvnservices\.com/(?:embed/)?mgid:uma:video:mtv\.com:\d+)"),
            rx!(r"(https?://(?:www\.)?facebook\.com/video/embed\?video_id=\d+)"),
            rx!(r#"(https?://cdnapi\.kaltura\.com/index\.php/kwidget/[^<>"']+)"#),
            rx!(r#"<iframe[^>]*src=["'](https?://(?:www\.)?bet\.com/[^<>"']+)"#),
        ] {
            if let Some(link) = first(re, s) {
                return self.add(link);
            }
        }
        if let Some(encoded) = first(
            rx!(r#"url=(https?%3A%2F%2Fapi\.soundcloud\.com%2Ftracks%2F[^<>"']+)"#),
            s,
        ) {
            return self.add(&percent_encoding::percent_decode_str(encoded).decode_utf8_lossy());
        }
        if let Some(link) = first(iframe(), s).and_then(|x| parse_http_url(x, Some(&p.url)))
            && !link.as_str().contains("worldstarhiphop")
        {
            self.push(Entry::new(link));
            return Ok(());
        }
        for re in [
            rx!(r#"v=playFLV\.php\?loc=(https?://[^"<>]+?\.(?:mp4|flv))&amp;"#),
            rx!(r#"(https?://hwcdn\.net/[a-z0-9]+/cds/\d+/\d+/\d+/[^"<>]+?\.(?:mp4|flv))"#),
            rx!(r#"v=(https?://[^/"]+\.com/[^"]*?/vid/[^"]+?\.(?:mp4|flv))"#),
            rx!(r#"addVariable\("file","(https?://[^"]+)""#),
            rx!(r#""(https?://hw-videos\.worldstarhiphop\.com/u/vid/[^"]+)""#),
        ] {
            if let Some(link) = first(re, s) {
                return self.add(link);
            }
        }
        Err(Error::Unsupported)
    }
    pub(super) fn player(&mut self, p: &Page) -> Result<()> {
        let title = first(
            rx!(r#"single-video__title entry-title["'][^>]*>([^<]+)"#),
            &p.body,
        )
        .map_or_else(|| leaf(&p.url).replace('-', " "), decode);
        for link in links(p).filter(|v| {
            rx!(r"^https?://\w+\.xtremestream\.(co|xyz)/player/index\.php\?data=[a-f0-9]{32}$")
                .is_match(v.as_str())
        }) {
            self.push(
                Entry::new(link)
                    .with_referer(Some(p.url.clone()))
                    .with_name(Some(format!("{title}.mp4"))),
            );
        }
        if self.items.is_empty() {
            for path in values(iframe(), &p.body) {
                if let Some(link) = parse_http_url(path, None) {
                    self.push(Entry::new(link));
                }
            }
        }
        if self.items.is_empty() {
            return Err(Error::Protocol);
        }
        Ok(())
    }
    pub(super) fn china(&mut self, p: &Page) -> Result<()> {
        let photo = p.url.path().starts_with("/photo/");
        let re = if photo {
            rx!(r"<title>([^<]+)")
        } else {
            rx!(r#"property=["']og:title["'] content=["']([^"']+)"#)
        };
        self.title = first(re, &p.body)
            .map(decode)
            .or_else(|| first(rx!(r"id-([a-f0-9]+)"), p.url.path()).map(str::to_owned));
        if photo {
            for raw in values(rx!(r#"(https?://img\.[^\s<>"']+)"#), &p.body) {
                self.add(&rx!(r"_600x0\.jpg$").replace_all(raw, ".jpg"))?;
            }
            return Ok(());
        }
        let mut bytes = None;
        if let Some(path) = first(rx!(r#"["'](/torrent/id-[a-f0-9]+\.html)"#), &p.body) {
            let q = self.get(&join(&p.url, path)?)?;
            bytes = first(rx!(r#"文件大小["']></i>([^<]+)"#), &q.body).and_then(|x| size(x, None));
            if let Some(path) = first(rx!(r#"["'](/download/id-[a-f0-9]+\.html)"#), &q.body) {
                let download = self.get(&join(&q.url, path)?)?;
                if let Some(link) = first(
                    rx!(r#"_download["']><div><a href=["'](https?://[^"']+)"#),
                    &download.body,
                ) {
                    self.add(link)?;
                }
            }
        }
        self.push(
            Entry::new(p.url.clone())
                .with_size(bytes)
                .with_name(self.title.as_ref().map(|t| format!("{t}.mp4"))),
        );
        Ok(())
    }
    pub(super) fn issue(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        let token = self
            .cookies
            .header_for(&p.url)
            .ok_or(Error::AccountRequired)?;
        let token = required(
            rx!(r"(?:^|;\s*)yn_caT=([^;]+)"),
            token.to_str().map_err(|_| Error::Protocol)?,
        )?;
        let id = required(rx!(r"/(?:issue|document/read)/(\d+)"), u.path())?;
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|_| Error::Io)?;
        bytes[6] = (bytes[6] & 15) | 64;
        bytes[8] = (bytes[8] & 63) | 128;
        let payload = serde_json::json!({"fp_token":format!("{:032x}",u128::from_be_bytes(bytes)),"country":"DE"});
        let v = std::thread::scope(|scope| {
            std::thread::Builder::new()
                .spawn_scoped(scope, || {
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|_| Error::Io)?;
                    runtime.block_on(issue_details(token, id, payload.to_string(), self.cancel))
                })
                .map_err(|_| Error::Io)?
                .join()
                .map_err(|_| Error::Io)?
        })?;
        if v["success"] != true {
            return Err(Error::AccountRequired);
        }
        let data = &v["data"];
        let mut title = field(&data["title"])
            .unwrap_or_else(|_| {
                u.path()
                    .trim_end_matches("/read")
                    .rsplit('/')
                    .next()
                    .unwrap_or(id)
            })
            .to_owned();
        if let Ok(group) = field(&data["group"]["name"])
            && !title.contains(group)
        {
            title = format!("{group} - {title}");
        }
        self.title = Some(decode(&title));
        let info = &data["details"];
        let base = field(&info["base_path"])?;
        let dir = field(&info["directories"]["large"])?;
        let images = array(&info["signed_images"]["large"])?;
        if images.is_empty() {
            return Err(Error::Protocol);
        }
        let width = images.len().to_string().len();
        for (i, image) in images.iter().enumerate() {
            let path = format!("{base}/{dir}/{}", field(image)?);
            self.push(
                Entry::new(url(&path)?).with_name(Some(format!("{:0width$}_{title}.jpg", i + 1))),
            );
            if self.full() {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn youku(&mut self, u: &Url) -> Result<()> {
        let source = if u.path().starts_with("/programs/") {
            self.request(u, &HeaderMap::new(), None, false)?
                .location
                .filter(|v| site_host(v) == Some("video.tudou.com"))
                .ok_or(Error::NotFound)?
        } else {
            u.clone()
        };
        let id = required(rx!(r"/(?:v_show/id_|v/)([a-z0-9=]+)"), source.path())?;
        let (host, code) = if site_host(&source) == Some("youku.com") {
            ("youku.com", "0401")
        } else {
            ("tudou.com", "0402")
        };
        self.cookies = CookieJar::default();
        self.cookies
            .set_domain(host, "xreferrer", "http://www.youku.com");
        let log = self.get(&url("https://log.mmstat.com/eg.js")?)?;
        let cna = required(rx!(r#"goldlog\.Etag="([^"]+)""#), &log.body)?;
        self.cookies.set_domain(host, "cna", cna);
        self.wait(12)?;
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| Error::Io)?
            .as_millis();
        let mut api = url("https://ups.youku.com/ups/get.json")?;
        api.query_pairs_mut().extend_pairs([
            ("vid", id),
            ("ccode", code),
            ("client_ip", "192.168.1.1"),
            ("utid", cna),
            ("client_ts", &ts.to_string()),
        ]);
        let v = json(&self.get(&api)?.body)?;
        let data = &v["data"];
        if number(&data["error"]["code"]) != Some(0) && !data["error"].is_null() {
            return Err(Error::NotFound);
        }
        let title = field(&data["video"]["title"]).unwrap_or(id);
        self.title = Some(decode(title));
        for stream in array(&data["stream"])? {
            let w = number(&stream["width"]).unwrap_or_default();
            let h = number(&stream["height"]).unwrap_or_default();
            if w == 0 || h == 0 {
                continue;
            }
            let segments = array(&stream["segs"])?;
            let width = segments.len().to_string().len();
            for (protocol, idx, path, item) in
                std::iter::once(("hls", 1, &stream["m3u8_url"], stream)).chain(
                    segments
                        .iter()
                        .filter(|v| field(&v["cdn_url"]).is_ok())
                        .enumerate()
                        .map(|(i, v)| ("http", i + 1, &v["cdn_url"], v)),
                )
            {
                if let Ok(raw) = field(path) {
                    let name = format!("{title}_{protocol}_{w}x{h}_{idx:0width$}.mp4");
                    self.push(
                        Entry::new(url(raw)?)
                            .with_name(Some(name))
                            .with_size(number(&item["size"]).filter(|n| *n > 0)),
                    );
                    if self.full() {
                        return Ok(());
                    }
                }
            }
        }
        Ok(())
    }
}
fn iframe() -> &'static Pattern {
    rx!(r#"<iframe[^>]*src=["']([^"']+)"#)
}

async fn issue_details(
    token: &str,
    id: &str,
    payload: String,
    cancel: &super::CancelToken,
) -> Result<super::Value> {
    let base = std::env::var(super::LOOPBACK_VAR)
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|p| *p != 0)
        .map_or_else(
            || "https://api.yumpu.news/1.0".to_owned(),
            |port| format!("http://127.0.0.1:{port}/1.0"),
        );
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .no_proxy()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|_| Error::Network)?;
    let connect = client
        .post(format!("{base}/auth/access/connect"))
        .header(http::header::CONTENT_TYPE, "application/json")
        .body(payload);
    let details = client.get(format!("{base}/documents/{id}/details"));
    let mut body = Vec::new();
    for request in [connect, details] {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let mut response = request
            .bearer_auth(token)
            .send()
            .await
            .map_err(|_| Error::Network)?;
        match response.status().as_u16() {
            200..=299 => {}
            401 | 403 => return Err(Error::AccountRequired),
            404 | 410 => return Err(Error::NotFound),
            429 => return Err(Error::RateLimited(None)),
            _ => return Err(Error::Protocol),
        }
        body.clear();
        while let Some(chunk) = response.chunk().await.map_err(|_| Error::Network)? {
            if cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            if body.len() + chunk.len() > 4 << 20 {
                return Err(Error::Protocol);
            }
            body.extend_from_slice(&chunk);
        }
    }
    serde_json::from_slice(&body).map_err(|_| Error::Protocol)
}
