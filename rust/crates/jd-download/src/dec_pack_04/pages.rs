use super::{
    Entry, Error, HeaderMap, Method, Pack, Page, Url, Value, check, decode, first, is_container,
    join, leaf, og, parse_http_url, read_text, redirect, rx, site_host, values,
};

impl Pack<'_> {
    pub(super) fn short(&mut self, mut u: Url) -> Result<(), Error> {
        let mut cookies = self.web.cookies();
        for _ in 0..self.options.max_pages {
            self.web.check()?;
            let r = self
                .web
                .api
                .get(&u, &HeaderMap::new(), cookies.header_for(&u))
                .map_err(|_| Error::Network)?;
            cookies.absorb(&u, r.headers());
            let status = r.status().as_u16();
            if matches!(status, 404 | 410) || status == 403 && self.host == "fc.lc" {
                return Err(Error::NotFound);
            }
            if status == 429 {
                return Err(Error::RateLimited(None));
            }
            let next = if let Some(target) = redirect(r.status(), r.headers(), &u) {
                target?
            } else if self.host == "fc.lc"
                && let Some(loc) = r
                    .headers()
                    .get("refresh")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| first(rx!(r"^\d+, (http.+)"), v))
            {
                join(&u, loc)?
            } else {
                if self.host == "d-ld.net" {
                    return Err(Error::NotFound);
                }
                let s = read_text(r)?;
                if let Some(loc) = first(rx!(r#"window\.location\s*=\s*['"](https?://[^'"]+)"#), &s)
                {
                    join(&u, loc)?
                } else if self.host == "efukt.com" {
                    return self.html(&u, &s);
                } else if rx!(r"recaptcha|h-captcha|turnstile|verificationForm|before-captcha")
                    .is_match(&s)
                {
                    return Err(Error::CaptchaRequired);
                } else {
                    let refresh = rx!(
                        r#"(?:\d+;url=|REDIRECT_URL\s*=\s*"|location\.replace\(")(https?://[^"]+)"#
                    );
                    let anchor =
                        rx!(r#"<a\s+[^>]*href=["']([^"']+)["'][^>]*>\s*(?:Get\s+Link|Continue)"#);
                    let raw = first(refresh, &s)
                        .or_else(|| first(anchor, &s))
                        .or_else(|| first(rx!(r#""url"\s*:\s*"([^"]+)""#), &s))
                        .ok_or(Error::Protocol)?;
                    join(&u, &raw.replace("\\/", "/"))?
                }
            };
            let target = parse_http_url(next.as_str(), None).ok_or(Error::Protocol)?;
            if self.host == "d-ld.net" || target.host_str() != u.host_str() {
                self.add(Entry::new(target));
                return Ok(());
            }
            if target.scheme() != "https" || target.port().is_some() || target == u {
                return Err(Error::Protocol);
            }
            u = target;
        }
        Err(Error::Protocol)
    }
    pub(super) fn dw(&mut self, u: &Url, s: &str) -> Result<(), Error> {
        if s.contains("404 - Page not found") {
            return Err(Error::NotFound);
        }
        let name = og(s)
            .or_else(|| u.path().split('/').nth(2).map(|v| v.replace('-', " ")))
            .ok_or(Error::Protocol)?;
        self.package = Some(name.clone());
        for raw in values(
            rx!(r#"src="(https?://[^"]+master\.m3u8)" type="application/x-mpegURL""#),
            s,
        ) {
            if self.full() {
                break;
            }
            self.add(Entry::new(join(u, raw)?).with_name(Some(name.clone())));
        }
        if self.items.is_empty() {
            let (kind, _) = leaf(u).split_once('-').ok_or(Error::Protocol)?;
            let p = self.get(&join(u, &format!("/playersources/v-{kind}"))?)?;
            for raw in values(rx!(r#"(https?://[^"]+\.mp4)"#), &p.body) {
                if self.full() {
                    break;
                }
                let file = first(rx!(r"(_[a-z]+_[a-z]+\.mp4)$"), raw).map(|q| format!("{name}{q}"));
                self.add(Entry::new(join(u, raw)?).with_name(file));
            }
            if self.items.is_empty() {
                return Err(Error::Protocol);
            }
        }
        Ok(())
    }
    pub(super) fn books(&mut self, u: &Url, s: &str) -> Result<(), Error> {
        if s.encode_utf16().count()<=200||rx!(r"ERROR - No se pudo encontrar informaci|Este enlace externo fue eliminado|Error 399").is_match(s){return Err(Error::NotFound)}
        let re = rx!(r"Descargar\(\)\s*\{\s*window\.location\s*=\s*'(http[^']+)'");
        if u.path() == "/descargar.php" {
            self.add(Entry::new(join(u, first(re, s).ok_or(Error::Protocol)?)?));
        } else {
            self.package = first(rx!(r"<h3[^>]*><strong>([^<]+)</strong></h3>"), s).map(decode);
            for m in rx!(r"openUnload\(\s*(\d+),\s*(\d+)[\d, ]*\)")
                .captures_iter(s)
                .take(self.options.max_pages)
            {
                if self.full() {
                    break;
                }
                let sec = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|_| Error::Io)?
                    .as_millis();
                let p = self.get(&join(
                    u,
                    &format!("/descargar.php?x={}&cual={}&sec={sec}", &m[1], &m[2]),
                )?)?;
                self.add(Entry::new(join(
                    u,
                    first(re, &p.body).ok_or(Error::Protocol)?,
                )?));
            }
        }
        if self.items.is_empty() {
            return Err(Error::Protocol);
        }
        Ok(())
    }
    pub(super) fn muses(&mut self, p: &Page) -> Result<(), Error> {
        let path = p.url.path().to_owned();
        if !path.starts_with("/forum/") {
            self.package = Some(
                path.strip_prefix("/comics/album/")
                    .map_or_else(|| leaf(&p.url).replace('-', " "), |v| v.replace('/', "-")),
            );
            self.links(&p.url, &p.body, rx!(r#"(/picture/[^<>"]+)""#));
            let cat = rx!(r#"(/index/category/[\w-]+)" data-original-title"#);
            let categories = if cat.is_match(&p.body) {
                cat
            } else {
                rx!(r#"['"](/album(?:/[\w-]+){2,3})['"]"#)
            };
            for sub in values(categories, &p.body) {
                if self.full() {
                    break;
                }
                if sub.split('/').count() > path.split('/').count() && !path.ends_with(sub) {
                    self.add(Entry::new(join(&p.url, sub)?));
                }
            }
            if self.items.is_empty() {
                self.links(&p.url, &p.body, rx!(r#"href="([^"]+/Issue-\d+)""#));
            }
            return Ok(());
        }
        let base = path
            .split("/page-")
            .next()
            .unwrap_or(&path)
            .trim_end_matches('/');
        self.package = og(&p.body).or_else(|| base.rsplit('/').next().map(|s| s.replace('-', " ")));
        for raw in values(
            rx!(r#"<a [^>]*href="((?:https?://|/)[^"]+)" target="_blank""#),
            &p.body,
        ) {
            if self.full() {
                break;
            }
            if let Some(url) = parse_http_url(raw, Some(&p.url))
                && !is_container(&url)
            {
                let name = url.path().contains("/forum/attachments/").then(|| {
                    rx!(r"-([a-z0-9]+)\.\d+$")
                        .replace_all(leaf(&url), ".$1")
                        .into_owned()
                });
                self.add(Entry::new(url).with_name(name));
            }
        }
        Ok(())
    }
    pub(super) fn games(&mut self, u: &Url, s: &str) -> Result<(), Error> {
        if s.contains("Error in Request") {
            return Err(Error::NotFound);
        }
        self.package =
            first(rx!(r"([^<>]+)\s+ROM\s+-\s+[^<]+\s+-\s+Emulator Games"), s).map(decode);
        let id = first(rx!(r#"data-id="(\d+)""#), s).ok_or(Error::NotFound)?;
        if let Some(form) = first(
            rx!(r#"(<form[^>]+action=["'][^"']*/download[^"']*["'].*?</form>)"#),
            s,
        ) {
            let action = first(rx!(r#"action=["']([^"']+)"#), form).ok_or(Error::Protocol)?;
            let target = join(u, action)?;
            if target.host_str() != u.host_str() {
                return Err(Error::Protocol);
            }
            let mut fields = url::form_urlencoded::Serializer::new(String::new());
            for m in rx!(r#"<input[^>]+name=["']([^"']+)["'][^>]*value=["']([^"']*)"#)
                .captures_iter(form)
            {
                fields.append_pair(&m[1], &m[2]);
            }
            let method = if rx!(r#"method=["']post"#).is_match(form) {
                Method::Post(fields.finish())
            } else {
                Method::Get
            };
            check(self.web.page(method, &target)?)?;
            self.web.set_last_url(Some(target));
        }
        let p = self.xhr(&join(u, "/prompt/")?, format!("get_type=post&get_id={id}"))?;
        let links: Vec<Value> = serde_json::from_str(&p.body).map_err(|_| Error::Protocol)?;
        let file = links
            .first()
            .and_then(Value::as_str)
            .ok_or(Error::Protocol)?;
        self.add(Entry::new(join(u, file)?));
        Ok(())
    }
    pub(super) fn festival(&mut self, u: &Url, s: &str) -> Result<(), Error> {
        if u.path() == "/bilder/" {
            for url in crate::crawl::extract_href_urls(s, u) {
                if self.full() {
                    break;
                }
                if site_host(&url) == Some(self.host) && url.path() != u.path() {
                    self.add(Entry::new(url));
                }
            }
            return Ok(());
        }
        let slug = leaf(u);
        let label = first(rx!(r"bilder.*(\d{4})"), slug)
            .map_or_else(|| slug.replace('-', " "), str::to_owned);
        self.package = Some(format!("FoB - {label}"));
        let nonce = first(rx!(r#"data-vc-public-nonce="([^"]+)""#), s).ok_or(Error::Protocol)?;
        for raw in
            values(rx!(r#"data-vc-grid-settings="(\{[^"]+)""#), s).take(self.options.max_pages)
        {
            if self.full() {
                break;
            }
            let data: Value =
                serde_json::from_str(&raw.replace("&quot;", "\"")).map_err(|_| Error::Protocol)?;
            let mut form = url::form_urlencoded::Serializer::new(String::new());
            form.append_pair("vc_action", "vc_get_vc_grid_data")
                .append_pair("data[visible_pages]", "5")
                .append_pair("_vcnonce", nonce);
            for key in [
                "page_id",
                "style",
                "action",
                "shortcode_id",
                "items_per_page",
                "tag",
            ] {
                let value = data.get(key).ok_or(Error::Protocol)?.to_string();
                let v = value.trim_matches('"');
                form.append_pair(&format!("data[{key}]"), v);
                if matches!(key, "action" | "tag") {
                    form.append_pair(key, v);
                }
                if key == "page_id" {
                    form.append_pair("vc_post_id", v);
                }
            }
            let p = self.xhr(&join(u, "/wp-admin/admin-ajax.php")?, form.finish())?;
            for image in values(rx!(r#"(/wp-content/uploads/[^<>"']+)"#), &p.body) {
                if self.full() {
                    break;
                }
                self.add(Entry::new(join(u, image)?).with_subdir(Some(format!("FoB/{label}"))));
            }
        }
        if self.items.is_empty() {
            return Err(Error::Protocol);
        }
        Ok(())
    }
    fn first_stream(&mut self, base: &Url, id: &str) -> Result<Option<Url>, Error> {
        let session = self.get(&join(base, "https://8tracks.com/sets/new?format=jsonh")?)?;
        let token = first(rx!(r#""play_token"\s*:\s*"?([a-z0-9_-]+)"#), &session.body)
            .ok_or(Error::Protocol)?;
        let player = join(
            &session.url,
            &format!(
                "/sets/{token}/play?player=sm&include=track%5Bfaved%2Bannotation%2Bartist_details%5D&mix_id={id}&format=jsonh"
            ),
        )?;
        let clip = self.get(&player)?;
        let data: Value = serde_json::from_str(&clip.body).map_err(|_| Error::Protocol)?;
        Ok([&data, &data["track"], &data["set"]["track"]]
            .into_iter()
            .find_map(|t| {
                t["track_file_stream_url"]
                    .as_str()
                    .and_then(|raw| parse_http_url(raw, None))
            }))
    }
    pub(super) fn tracks(&mut self, u: &Url, s: &str) -> Result<(), Error> {
        if s.contains("Sorry, that page doesn't exist")
            || s.contains("This page has vanished")
            || u.path().starts_with("/explore/")
        {
            return Err(Error::NotFound);
        }
        if u.path().starts_with("/tracks/") {
            let artist = first(rx!(r#"<h2 id="artist_name">([^<]+)"#), s).ok_or(Error::Protocol)?;
            let album = first(rx!(r">Album:</strong>(.*?)&nbsp;"), s).ok_or(Error::Protocol)?;
            let song = first(rx!(r#""name":"([^"]+)""#), s).ok_or(Error::Protocol)?;
            let name = format!("{} - {} - {song}.mp3", artist.trim(), album.trim());
            self.add(Entry::new(u.clone()).with_name(Some(decode(&name))));
            return Ok(());
        }
        let id = first(rx!(r"(?:mix_id=|/mixes/)(\d+)"), s).ok_or(Error::NotFound)?;
        let count = first(rx!(r#"(?:class="gray">\(|id="tracks_count">)(\d+)"#), s)
            .and_then(|v| v.parse::<usize>().ok())
            .ok_or(Error::NotFound)?;
        let name = og(s)
            .or_else(|| first(rx!(r#"alt="([^"]+)" id="cover_art""#), s).map(decode))
            .or_else(|| first(rx!(r#"class="cover" alt="([^"]+)""#), s).map(decode))
            .unwrap_or_else(|| leaf(u).to_owned());
        self.package = Some(name.clone());
        let mut stream = self.first_stream(u, id)?;
        let p = self.get(&join(
            u,
            &format!("/mixes/{id}/tracks_for_international.jsonh"),
        )?)?;
        let data: Value = serde_json::from_str(&p.body).map_err(|_| Error::Protocol)?;
        let tracks = data["tracks"].as_array().ok_or(Error::Protocol)?;
        let width = if count < 100 { 2 } else { 3 };
        for (i, t) in tracks
            .iter()
            .take(count.min(self.options.max_items))
            .enumerate()
        {
            let n = format!("{:0width$}", i + 1);
            let file = match (t["performer"].as_str(), t["name"].as_str()) {
                (Some(artist), Some(song)) => format!("{n}.{artist} - {song}.mp3"),
                _ => format!("{name}_track{n}.mp3"),
            };
            let url = stream
                .take()
                .or_else(|| {
                    t["track_file_stream_url"]
                        .as_str()
                        .and_then(|v| parse_http_url(v, None))
                })
                .or_else(|| {
                    t["id"]
                        .as_u64()
                        .and_then(|id| parse_http_url(&format!("/tracks/{id}"), Some(u)))
                })
                .ok_or(Error::Unsupported)?;
            self.add(Entry::new(url).with_name(Some(file)));
        }
        Ok(())
    }
}
