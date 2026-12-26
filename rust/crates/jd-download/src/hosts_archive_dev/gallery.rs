use super::{
    Error, File, HeaderMap, HeaderValue, Method, Page, Value, Web, checked, decode, first, header,
    join, json, rx, site_host,
};

fn scripts(body: &str) -> impl Iterator<Item = Value> + '_ {
    rx!(r#"<script[^>]*type\s*=\s*["']application/json["'][^>]*>(.*?)</script>"#)
        .captures_iter(body)
        .filter_map(|c| serde_json::from_str(c.get(1)?.as_str()).ok())
}

impl File {
    pub(super) fn civitai(&mut self, s: &mut Web<'_>) -> Result<(), Error> {
        let page = checked(s.page(Method::Get, &self.source)?)?;
        let queries = scripts(&page.body)
            .find_map(|mut v| {
                v.pointer_mut("/props/pageProps/trpcState/json/queries")
                    .map(Value::take)
            })
            .ok_or(Error::Invalid)?;
        let data = queries
            .as_array()
            .ok_or(Error::Invalid)?
            .iter()
            .find(|q| q["queryKey"][0] == serde_json::json!(["image", "get"]))
            .and_then(|q| q.pointer("/state/data"))
            .ok_or(Error::Missing)?;
        let key = data["url"].as_str().ok_or_else(|| {
            if data["nsfwLevel"].as_u64().unwrap_or_default() > 1 {
                Error::AccountRequired
            } else {
                Error::Invalid
            }
        })?;
        if !rx!(r"^[a-z0-9_-]+$").is_match(key) {
            return Err(Error::Invalid);
        }
        let name = data["name"]
            .as_str()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| {
                self.source
                    .path()
                    .trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .unwrap_or_default()
            });
        let mut name = decode(name.split('?').next().ok_or(Error::Invalid)?);
        if !name.contains('.')
            && let Some(ext) = data["mimeType"]
                .as_str()
                .and_then(|v| v.split_once('/'))
                .map(|(_, v)| v)
        {
            name.push('.');
            name.push_str(if ext == "jpeg" { "jpg" } else { ext });
        }
        self.metadata(Some(&name), data["metadata"]["size"].as_u64());
        if let Some(src) = first(
            rx!(
                r#"class="mantine-it6rft"\s+src="(https://image\.civitai\.com/[^"]+/original=true/[^"]+)"#
            ),
            &page.body,
        ) {
            self.media = join(&page.url, &decode(src))?;
        } else {
            let mut media = join(
                &page.url,
                &format!("https://image.civitai.com/xG1nkqKTMzGDvpLrqFT7WA/{key}"),
            )?;
            let video = data["type"] == "video";
            media
                .path_segments_mut()
                .map_err(|()| Error::Invalid)?
                .push(if video {
                    "optimized=true"
                } else {
                    "original=true"
                })
                .push(&name);
            if !video && let Some(width) = data["metadata"]["width"].as_u64() {
                self.fallback = Some(join(
                    &page.url,
                    &media
                        .as_str()
                        .replace("/original=true/", &format!("/width={width}/")),
                )?);
            }
            self.media = media;
        }
        self.validate(&self.media)
    }

    pub(super) fn post(&mut self, s: &mut Web<'_>) -> Result<(), Error> {
        let url = join(
            &self.source,
            &format!("/api/v1{}", self.source.path().trim_end_matches('/')),
        )?;
        let mut headers = HeaderMap::new();
        headers.insert(header::ACCEPT, HeaderValue::from_static("text/css"));
        let data = json(&checked(s.page_with_headers(
            Method::Get,
            &url,
            &headers,
        )?)?)?;
        let post = data.get("post").unwrap_or(&data);
        let item = std::iter::once(&post["file"])
            .chain(post["attachments"].as_array().into_iter().flatten())
            .find(|f| f["path"].as_str().is_some_and(|v| v.starts_with('/')))
            .ok_or(Error::Unsupported)?;
        let path = item["path"].as_str().ok_or(Error::Invalid)?;
        let sub = if self.host == "pawchive.pw" {
            "file."
        } else {
            ""
        };
        self.media = join(&url, &format!("https://{sub}{}/data{path}", self.host))?;
        if !self.media.path().starts_with("/data/") {
            return Err(Error::Invalid);
        }
        self.metadata(
            item["name"].as_str().or_else(|| path.rsplit('/').next()),
            item["size"].as_u64(),
        );
        Ok(())
    }

    pub(super) fn pin(&mut self, s: &mut Web<'_>) -> Result<(), Error> {
        let mut page = checked(s.page(Method::Get, &self.source)?)?;
        if let Some(target) = first(rx!(r#"window\.location\s*=\s*"([^"]+)""#), &page.body) {
            let next = join(&page.url, target)?;
            if target.contains("show_error=true") || site_host(&next) != Some(self.host) {
                return Err(Error::Missing);
            }
            if next != page.url {
                page = checked(s.page(Method::Get, &next)?)?;
            }
        }
        if !page.url.path().starts_with("/pin/") || page.body.contains("PinNotFound") {
            return Err(Error::Missing);
        }
        let id = page
            .url
            .path()
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .ok_or(Error::Invalid)?;
        let body = &page.body;
        let video = rx!(r#""(?:videos|videoDataV2)"\s*:\s*"#)
            .find_iter(body)
            .find_map(|m| {
                let v = serde_json::Deserializer::from_str(&body[m.end()..])
                    .into_iter::<Value>()
                    .next()?
                    .ok()?;
                v.pointer("/videoList/v720P/url")
                    .or_else(|| v.pointer("/videoList720P/v720P/url"))?
                    .as_str()
                    .map(str::to_owned)
            });
        let mut title = first(rx!(r"<title>\s*([^<]+)</title>"), body).map(str::to_owned);
        let high = first(
            rx!(r#"fetchpriority=["']high["']\s+href=["'](https://[^"']+)"#),
            body,
        );
        let raw = if let Some(raw) = video.or_else(|| high.map(decode)) {
            raw
        } else {
            let pin = pin_data(s, &page, id)?;
            title = pin["title"].as_str().map(str::to_owned).or(title);
            [
                "/videos/video_list/V_1080P/url",
                "/videos/video_list/V_720P/url",
                "/videos/video_list/V_480P/url",
                "/images/url",
                "/images/orig/url",
                "/imageSpec_orig/url",
            ]
            .iter()
            .find_map(|p| pin.pointer(p)?.as_str())
            .or_else(|| {
                pin["images"]
                    .as_object()?
                    .values()
                    .filter_map(|v| Some((v["height"].as_u64()?, v["url"].as_str()?)))
                    .max_by_key(|&(height, _)| height)
                    .map(|(_, url)| url)
            })
            .ok_or(Error::Missing)?
            .to_owned()
        };
        self.media = join(&page.url, &raw)?;
        self.validate(&self.media)?;
        let ext = first(rx!(r"\.([a-z0-9]{2,5})$"), self.media.path()).unwrap_or("jpg");
        let name = title.filter(|t| !t.trim().is_empty()).map_or_else(
            || format!("{id}.{ext}"),
            |t| format!("{id}_{}.{ext}", t.trim()),
        );
        self.metadata(Some(&name), None);
        Ok(())
    }
}

fn pin_data(s: &mut Web<'_>, page: &Page, id: &str) -> Result<Value, Error> {
    for mut v in scripts(&page.body) {
        for path in [
            "/response/data/v3GetPinQuery/data",
            "/initialReduxState/resources/PinResource/0/data",
        ] {
            if let Some(pin) = v.pointer_mut(path) {
                return Ok(pin.take());
            }
        }
    }
    let mut api = join(&page.url, "/resource/PinResource/get/")?;
    let options = serde_json::json!({"options":{"field_set_key":"detailed","ptrf":null,"fetch_visual_search_objects":true,"id":id},"context":{}});
    api.query_pairs_mut()
        .append_pair("source_url", page.url.path())
        .append_pair("data", &options.to_string())
        .append_pair(
            "module_path",
            "Pin(show_pinner=true, show_board=true, is_original_pin_in_related_pins_grid=true)",
        );
    let mut v = json(&checked(s.page(Method::Get, &api)?)?)?;
    for path in ["/resource_response/data", "/resource_data_cache/0/data"] {
        if let Some(pin) = v.pointer_mut(path) {
            return Ok(pin.take());
        }
    }
    Err(Error::Missing)
}
