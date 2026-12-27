use super::{
    Crawler, Entry, Error, HashSet, HeaderMap, HeaderValue, Result, Url, Value, decode,
    extract_href_urls, field, first, header, join, json, leaf, list, number, query, required, rx,
    size, url, values,
};
impl Crawler<'_> {
    pub(super) fn disk(&mut self, u: &Url) -> Result<()> {
        self.title = Some(leaf(u).to_owned());
        let mut s = self.get(u)?.body;
        if s.contains("找不到您需要的页面")
            || s.contains("可能您访问的内容已经删除")
            || s.contains("所有文件(0)")
        {
            return Err(Error::NotFound);
        }
        let last = values(rx!(r"\?tag=ALLFILES&p=(\d+)"), &s)
            .filter_map(|v| v.parse().ok())
            .max()
            .unwrap_or(1);
        for i in 1..=self.options.max_pages.min(last) {
            if self.full() {
                break;
            }
            if i > 1 {
                s = self.get(&join(u, &format!("?p={i}"))?)?.body;
            }
            let re =
                rx!(r#"'(/[a-z0-9]+/.*?\.html)'.*?blank'>(.*?)</a.*?(\d+(?:\.\d+)?\s*[kmgt]?b)"#);
            if !re.is_match(&s) && !s.contains("此处有个隐藏文件") {
                return Err(Error::Protocol);
            }
            for c in re.captures_iter(&s) {
                let name = decode(&c[2].replace("<font color=\"#FF0000\">[新]</font>", ""));
                self.push(
                    Entry::new(join(&url("http://vdisk.cn/")?, &c[1])?)
                        .with_name(Some(name))
                        .with_size(size(&c[3], Some(true))),
                );
            }
        }
        Ok(())
    }
    pub(super) fn fc2(&mut self, u: &Url) -> Result<()> {
        let mut next = join(u, &format!("{}/content", u.path()))?;
        for i in 1..=self.options.max_pages {
            let p = self.get(&next)?;
            let s = &p.body;
            if i == 1 {
                self.title = Some(decode(
                    first(rx!(r#"class="memberName"[^<]*>([^<]+)<"#), s)
                        .unwrap_or_else(|| leaf(u))
                        .trim(),
                ));
            }
            if s.contains("noList_notice") || s.contains("each_btm_number\">0</span>") {
                break;
            }
            let before = self.items.len();
            for v in values(rx!(r#"(https?://[^/"'\s<>]+/(?:a/)?content/[a-z0-9]+)"#), s) {
                let name = s
                    .split_once(v)
                    .and_then(|(_, tail)| {
                        first(
                            rx!(r#"^"[^<]*class="c-boxList-111_video_ttl">([^<]+)"#),
                            tail,
                        )
                    })
                    .map(|t| {
                        format!(
                            "{}_{}.mp4",
                            self.title.as_deref().unwrap_or_default(),
                            decode(t.trim())
                        )
                    });
                self.push(Entry::new(url(v)?).with_name(name));
                if self.full() {
                    return Ok(());
                }
            }
            if before == self.items.len() {
                break;
            }
            let Some(n) = extract_href_urls(s, &p.url)
                .into_iter()
                .find(|v| query(v, "page") == Some((i + 1).to_string()))
            else {
                break;
            };
            next = n;
        }
        Ok(())
    }
    pub(super) fn vine(&mut self, u: &Url) -> Result<()> {
        let s = self.get(u)?.body;
        if !s.contains("profile-details") {
            return Err(Error::NotFound);
        }
        let id = required(
            rx!(r"(?:vine://tw/user/|android-app://co\.vine\.android/vine/user-id/)(\d+)"),
            &s,
        )?;
        self.title = Some(leaf(u).to_owned());
        for i in 1..=self.options.max_pages {
            let data = json(
                &self
                    .get(&url(&format!(
                        "https://vine.co/api/timelines/users/{id}?page={i}&anchor=00&size=99"
                    ))?)?
                    .body,
            )?;
            let before = self.items.len();
            for r in list(&data["data"]["records"])? {
                let v = field(&r["permalinkUrl"])?;
                if !rx!(r"^https?://(?:www\.)?vine\.co/v/[a-z0-9]+$").is_match(v) {
                    continue;
                }
                let link = url(v)?;
                let name = format!(
                    "{}.mp4",
                    field(&r["description"]).unwrap_or_else(|_| leaf(&link))
                );
                self.push(Entry::new(link).with_name(Some(name)));
            }
            if self.full()
                || self.items.len() == before
                || number(&data["data"]["count"]).is_ok_and(|n| self.items.len() as u64 >= n)
            {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn board(&mut self, u: &Url) -> Result<()> {
        let id = required(rx!(r"threads/(\d+)"), u.path())?;
        let target = first(rx!(r"(?:post|p=)(\d+)"), u.as_str());
        let mut next = u.clone();
        for i in 1..=self.options.max_pages {
            let p = self.get(&next)?;
            if p.body.contains("standard_error") {
                return Err(Error::NotFound);
            }
            let before = self.items.len();
            for c in rx!(r#"<li[^>]*id\s*=\s*"post_(\d+)"[^>]*>(.*?)</li>"#).captures_iter(&p.body)
            {
                let post = &c[2];
                let pid = first(rx!(r#"name\s*=\s*"post(\d+)"#), post).unwrap_or(&c[1]);
                if target.is_some_and(|t| t != pid) {
                    continue;
                }
                let Some(body) = first(
                    rx!(
                        r#"(?:<h2 class="title icon">|<div\s*class\s*=\s*"content"\s*>)(.*?)(?:<div\s*class\s*=\s*"(?:after_content|postfoot)"|$)"#
                    ),
                    post,
                ) else {
                    continue;
                };
                let title = first(rx!(r"<blockquote[^>]*>\s*<b>(.*?)</b>"), post)
                    .or_else(|| first(rx!(r"<h2[^>]*>(.*?)</h2>"), post))
                    .map(|s| decode(rx!(r"<[^>]*>").replace_all(s, "").trim()))
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("{id}_{pid}"));
                for v in values(
                    rx!(r#"<a href="(https?://[^"]+)"#),
                    &body.replace("&#91;", "["),
                ) {
                    let raw = first(rx!(r"^https?://\[img\](.*?)\[/img\]"), v).unwrap_or(v);
                    if let Ok(link) = url(raw) {
                        self.push(
                            Entry::new(link)
                                .with_package(Some(title.clone()))
                                .with_subdir(Some(title.clone())),
                        );
                    }
                }
            }
            if self.full()
                || target.is_some()
                || u.path().contains("/page")
                || before == self.items.len()
            {
                break;
            }
            let Some(n) = extract_href_urls(&p.body, &p.url).into_iter().find(|v| {
                v.path().starts_with(&format!("/threads/{id}-"))
                    && v.path().ends_with(&format!("/page{}", i + 1))
            }) else {
                break;
            };
            next = n;
        }
        Ok(())
    }
    pub(super) fn vsco(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        let user = u
            .host_str()
            .and_then(|h| h.strip_suffix(".vsco.co"))
            .filter(|h| *h != "www")
            .or_else(|| u.path().split('/').nth(1))
            .ok_or(Error::Protocol)?;
        let root = json(
            &required(
                rx!(r"window\.__PRELOADED_STATE__\s*=\s*(\{.*?\});?\s*</script>"),
                &p.body,
            )?
            .replace(":undefined", ":null"),
        )?;
        if rx!(r"/(?:media|video)/").is_match(p.url.path()) {
            return self.photo(user, &root["medias"]["byId"][leaf(&p.url)]["media"]);
        }
        self.title = Some(user.to_owned());
        let id = number(&root["sites"]["siteByUsername"][user]["site"]["id"])?.to_string();
        let page = &root["medias"]["bySiteId"][&id];
        for row in list(&page["medias"])? {
            let kind = field(&row["type"])?;
            let key = &row[kind];
            let key = key.as_str().map_or_else(|| key.to_string(), str::to_owned);
            self.photo(user, &root["entities"][format!("{kind}s")][key])?;
            if self.full() {
                return Ok(());
            }
        }
        let mut cursor = page["nextCursor"].as_str().unwrap_or_default().to_owned();
        let mut seen = HashSet::new();
        for _ in 1..self.options.max_pages {
            if self.full() || cursor.is_empty() || !seen.insert(cursor.clone()) {
                break;
            }
            let token =
                field(&root["users"]["currentUser"]["tkn"]).map_err(|_| Error::AccountRequired)?;
            let mut headers = HeaderMap::new();
            headers.insert(
                header::AUTHORIZATION,
                HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| Error::Protocol)?,
            );
            headers.insert(
                "X-Requested-With",
                HeaderValue::from_static("XMLHttpRequest"),
            );
            let mut api = url("https://vsco.co/api/3.0/medias/profile")?;
            api.query_pairs_mut()
                .append_pair("site_id", &id)
                .append_pair("limit", "14")
                .append_pair("cursor", &cursor);
            let data = json(&self.request(&api, &headers, None)?.body)?;
            let rows = list(&data["media"])?;
            for row in rows {
                self.photo(user, &row[field(&row["type"])?])?;
            }
            if rows.len() < 14 {
                break;
            }
            data["next_cursor"]
                .as_str()
                .unwrap_or_default()
                .clone_into(&mut cursor);
        }
        Ok(())
    }
    fn photo(&mut self, user: &str, v: &Value) -> Result<()> {
        let id = field(&v["id"]).or_else(|_| field(&v["_id"]))?;
        let video = v["isVideo"] == true || v["is_video"] == true;
        let hls = field(&v["playbackUrl"]).or_else(|_| field(&v["playback_url"]));
        let raw = hls.or_else(|_| {
            if video {
                field(&v["videoUrl"]).or_else(|_| field(&v["video_url"]))
            } else {
                field(&v["responsiveUrl"]).or_else(|_| field(&v["responsive_url"]))
            }
        })?;
        let link = if raw.starts_with("http") {
            url(raw)?
        } else {
            url(&format!("https://{}", raw.trim_start_matches('/')))?
        };
        let ext = if hls.is_ok() {
            "mp4"
        } else {
            first(rx!(r"\.([a-z0-9]{2,5})$"), leaf(&link)).unwrap_or(if video {
                "mp4"
            } else {
                "jpg"
            })
        };
        let name = format!("{user}_{id}.{ext}");
        let bytes = number(&v["imageMeta"]["fileSize"])
            .or_else(|_| number(&v["image_meta"]["file_size"]))
            .ok();
        self.push(Entry::new(link).with_name(Some(name)).with_size(bytes));
        Ok(())
    }
}
