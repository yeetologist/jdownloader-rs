use super::{
    Entry, Error, HashSet, HeaderMap, HeaderValue, Method, Pack, Page, Url, Value, check, decode,
    first, header, is_container, join, leaf, og, on_domain, parse_http_url, rx, title, values,
};

fn json(raw: &str) -> Result<Value, Error> {
    serde_json::from_str(raw).map_err(|_| Error::Protocol)
}
fn string(v: &Value) -> Result<&str, Error> {
    v.as_str().filter(|s| !s.is_empty()).ok_or(Error::Protocol)
}
fn bearer(headers: &mut HeaderMap, body: &str) -> Result<(), Error> {
    let data = json(body)?;
    let token = string(&data["token"])?;
    headers.insert(
        header::AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| Error::Protocol)?,
    );
    Ok(())
}

impl Pack<'_> {
    pub(super) fn fex(&mut self) -> Result<(), Error> {
        let base = join(&self.root, "https://api.fex.net/api/v2/file/")?;
        let id = leaf(&self.root).to_owned();
        let sub = self
            .root
            .fragment()
            .map_or_else(String::new, |f| format!("/{f}"));
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        bearer(
            &mut headers,
            &self
                .get(&join(&base, "../../v1/anonymous/upload-token")?)?
                .body,
        )?;
        self.web.seed_domain("fex.net", "G_ENABLED_IDPS", "google");
        let mut share = "share";
        for n in 1..=self.options.max_pages {
            let target = |part: &str| {
                join(
                    &base,
                    &format!(
                        "{part}/children/{id}{sub}?page={n}&sort_by=name&per_page=500&is_desc=1"
                    ),
                )
            };
            let mut page = self
                .web
                .page_with_headers(Method::Get, &target(share)?, &headers)?;
            if page.status == 401 {
                let pw = self
                    .options
                    .password
                    .as_ref()
                    .ok_or(Error::PasswordRequired)?;
                let body = serde_json::json!({"password":pw}).to_string();
                let auth = self.web.page_with_headers(
                    Method::Post(body),
                    &join(&base, &format!("share/{id}/auth"))?,
                    &headers,
                )?;
                if matches!(auth.status, 400 | 401 | 403) {
                    return Err(Error::PasswordRequired);
                }
                bearer(&mut headers, &check(auth)?.body)?;
                share = "share/s";
                page = self
                    .web
                    .page_with_headers(Method::Get, &target(share)?, &headers)?;
                if page.status == 401 {
                    return Err(Error::PasswordRequired);
                }
            }
            let data = json(&check(page)?.body)?;
            if let Some(children) = data["children"].as_array() {
                for file in children {
                    if self.full() {
                        return Ok(());
                    }
                    let fid = file["id"].as_u64().ok_or(Error::Protocol)?;
                    let name = string(&file["name"])?.to_owned();
                    let entry = if file["is_dir"] == true {
                        Entry::new(join(&base, &format!("https://fex.net/s/{id}#{fid}"))?)
                            .with_subdir(Some(name))
                    } else {
                        string(&file["download_url"])?;
                        Entry::new(join(
                            &base,
                            &format!("https://fex.net/folder/{id}/file/{fid}"),
                        )?)
                        .with_name(Some(name))
                        .with_size(file["size"].as_u64().filter(|v| *v > 0))
                    };
                    self.add(entry.with_password(self.options.password.clone()));
                }
            }
            if self.full()
                || data["pagination"]["pages"]
                    .as_u64()
                    .is_none_or(|pages| pages <= n as u64)
            {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn topic(&mut self) -> Result<(), Error> {
        let u = self.root.clone();
        let path = u.path().trim_end_matches('/');
        let p = self.get(&join(&u, &format!("{path}.json"))?)?;
        if p.body.trim_start().starts_with('<') {
            self.package = og(&p.body);
            self.post(&p.body, true);
            self.rename_images();
            return Ok(());
        }
        let data = json(&p.body)?;
        self.package = data["title"]
            .as_str()
            .or_else(|| data["fancy_title"].as_str())
            .map(decode);
        let stream = &data["post_stream"];
        let mut loaded = HashSet::new();
        for post in stream["posts"].as_array().into_iter().flatten() {
            if let Some(id) = post["id"].as_u64() {
                loaded.insert(id);
            }
            if let Some(s) = post["cooked"].as_str() {
                self.post(s, post["post_number"] == 1);
            }
            if self.full() {
                break;
            }
        }
        if let Some(id) = first(rx!(r"/t/(?:[\w-]+/)?(\d+)"), path) {
            let missing: Vec<_> = stream["stream"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_u64)
                .filter(|i| !loaded.contains(i))
                .collect();
            for chunk in missing.chunks(20).take(self.options.max_pages - 1) {
                if self.full() {
                    break;
                }
                let mut url = join(&u, &format!("/t/{id}/posts.json"))?;
                for post in chunk {
                    url.query_pairs_mut()
                        .append_pair("post_ids[]", &post.to_string());
                }
                let extra = json(&self.get(&url)?.body)?;
                for post in extra["post_stream"]["posts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    if let Some(s) = post["cooked"].as_str() {
                        self.post(s, false);
                    }
                }
            }
        }
        self.rename_images();
        Ok(())
    }
    fn post(&mut self, s: &str, images: bool) {
        for m in
            rx!(r#"<a\b[^>]*?\shref=["']([^"']+)["'][^>]*>([^<]*)|<img\b([^>]+)>"#).captures_iter(s)
        {
            if self.full() {
                break;
            }
            let raw = if let Some(a) = m.get(1) {
                a.as_str()
            } else if images
                && let Some(tag) = m.get(3)
                && tag.as_str().contains("class=\"animated\"")
                && let Some(src) = first(rx!(r#"\ssrc="(https?://[^"]+)""#), tag.as_str())
            {
                src
            } else {
                continue;
            };
            if !raw.starts_with('/') && !raw.starts_with("http") {
                continue;
            }
            let Some(url) = parse_http_url(raw, Some(&self.root)) else {
                continue;
            };
            let script = url.path().contains("/uploads/") && url.path().ends_with(".funscript");
            let name = m
                .get(2)
                .map(|v| v.as_str().trim())
                .filter(|v| script && v.ends_with(".funscript"))
                .map(decode);
            if image_url(&url) {
                if !images {
                    continue;
                }
            } else if !script
                && !rx!(r"\.(mp4|mkv|wmv|mov|avi|m4v|webm)$").is_match(url.path())
                && !url.host_str().is_some_and(|h| {
                    crate::providers::host_provider(h).is_some()
                        || crate::providers::is_media_site(h)
                })
                && !is_container(&url)
            {
                continue;
            }
            self.add(Entry::new(url).with_name(name));
        }
    }
    fn rename_images(&mut self) {
        let base = self
            .items
            .iter()
            .filter_map(|v| v.name.as_ref())
            .find(|v| v.ends_with(".funscript"))
            .and_then(|v| v.split('.').next())
            .map(str::to_owned)
            .or_else(|| {
                self.package
                    .as_ref()
                    .map(|t| rx!(r#"[\\/:*?"<>|]"#).replace_all(t, "").trim().to_owned())
            });
        if let Some(b) = base {
            for (i, item) in self
                .items
                .iter_mut()
                .filter(|e| image_url(&e.url))
                .enumerate()
            {
                let ext = leaf(&item.url).rsplit('.').next().unwrap_or("bin");
                item.name = crate::hostweb::text::safe_component(&format!("{b}-{}.{ext}", i + 1));
            }
        }
    }
    pub(super) fn xhr(&mut self, url: &Url, body: String) -> Result<Page, Error> {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-requested-with",
            HeaderValue::from_static("XMLHttpRequest"),
        );
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_str(&url.origin().ascii_serialization())
                .map_err(|_| Error::Protocol)?,
        );
        if self.host == "embedy.cc" {
            headers.insert("embedyext", HeaderValue::from_static("1"));
        }
        check(
            self.web
                .page_with_headers(Method::Post(body), url, &headers)?,
        )
    }
    pub(super) fn embedy(&mut self, u: &Url, s: &str) -> Result<(), Error> {
        let id = leaf(u);
        let name = og(s).unwrap_or_else(|| id.to_owned());
        self.package = Some(name.clone());
        let body = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("video", id)
            .finish();
        let data = json(
            &self
                .xhr(&join(u, "https://embedy.cc/video.get/")?, body)?
                .body,
        )?;
        for (quality, link) in data
            .pointer("/response/1/files")
            .and_then(Value::as_object)
            .ok_or(Error::Protocol)?
        {
            if self.full() {
                break;
            }
            if let Some(url) = link.as_str().and_then(|v| parse_http_url(v, None)) {
                let local = url.host_str().is_some_and(|h| on_domain(h, "embedy.cc"));
                self.add(
                    Entry::new(url)
                        .with_name(local.then(|| format!("{name}_{quality}.mp4")))
                        .with_referer(local.then(|| u.clone())),
                );
            }
        }
        Ok(())
    }
    pub(super) fn fembed(&mut self, u: &Url, s: &str) -> Result<(), Error> {
        let id = leaf(u);
        let mut name = title(s);
        if u.path().starts_with("/v/") {
            name = title(&self.get(&join(u, &format!("/f/{id}"))?)?.body).or(name);
        }
        let name = name
            .as_deref()
            .unwrap_or(id)
            .trim_end_matches("Free download")
            .trim_end()
            .trim_end_matches('-')
            .trim_end();
        let mut videos = vec![];
        for source in values(rx!(r"<source\s+(src[^>]+)>"), s) {
            if let (Some(file), Some(kind)) = (
                first(rx!(r#"src\s*=\s*["']?([^\s"']+)"#), source),
                first(rx!(r#"type\s*=\s*["']?video/(\w+)"#), source),
            ) {
                let label = first(rx!(r#"title\s*=\s*"(\d+p)"#), source).unwrap_or("1080p");
                videos.push(serde_json::json!({"file":file,"label":label,"type":kind}));
            }
        }
        if videos.is_empty() && !u.host_str().is_some_and(|h| on_domain(h, "fileone.tv")) {
            let page = check(self.web.page(
                Method::Post(String::new()),
                &join(u, &format!("/api/source/{id}"))?,
            )?)?;
            let response = json(&page.body)?;
            if response["success"] != true {
                return Err(Error::NotFound);
            }
            let data = &response["data"];
            videos = if let Some(raw) = data.as_str() {
                serde_json::from_str(raw).map_err(|_| Error::Protocol)?
            } else {
                data.as_array().ok_or(Error::Protocol)?.clone()
            };
        }
        let best = videos
            .iter()
            .max_by_key(|v| {
                v["label"]
                    .as_str()
                    .and_then(|l| l.trim_end_matches('p').parse::<u32>().ok())
            })
            .ok_or(Error::NotFound)?;
        let filename = format!(
            "{name}-{}.{}",
            string(&best["label"])?,
            string(&best["type"])?
        );
        self.add(Entry::new(join(u, string(&best["file"])?)?).with_name(Some(filename)));
        Ok(())
    }
}
fn image_url(url: &Url) -> bool {
    rx!(r"\.(jpg|jpeg|png|gif|webp|bmp|tiff|avif)$").is_match(url.path())
}
