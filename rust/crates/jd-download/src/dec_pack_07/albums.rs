use super::{
    Crawler, Entry, Error, HashSet, HeaderMap, HeaderValue, Page, Result, Url, Value, field,
    header, join, json, leaf, number, referer_headers, required, rows, rx, title, url, url_name,
};
use serde_json::json;

impl Crawler<'_> {
    pub(super) fn huaban(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        let id = leaf(u);
        self.title = title(&p.body).or_else(|| Some(id.to_owned()));
        let props = json(required(
            rx!(r#"type=["']application/json["']>\s*(\{.*?\})\s*</script>"#),
            &p.body,
        )?)?;
        let data = &props["props"]["pageProps"];
        let count = number(&data["serversideBoard"]["pin_count"]).unwrap_or_default();
        if count == 0 {
            return Err(Error::NotFound);
        }
        let mut pins = data["serverSidePins"].clone();
        let mut seen = HashSet::new();
        let mut headers = HeaderMap::new();
        headers.insert(header::ACCEPT, HeaderValue::from_static("application/json"));
        headers.insert(
            "x-requested-with",
            HeaderValue::from_static("XMLHttpRequest"),
        );
        for page in 1..=self.options.max_pages {
            let before = seen.len();
            let mut last = 0;
            for pin in rows(&pins) {
                let Some(pid) = number(&pin["pin_id"]).filter(|v| *v > 0) else {
                    continue;
                };
                if !["user_id", "via_user_id"]
                    .iter()
                    .any(|k| number(&pin[k]).is_some_and(|n| n > 0))
                    || !seen.insert(pid)
                {
                    continue;
                }
                last = pid;
                let link = if let Some(key) = pin["file"]["key"].as_str() {
                    format!("https://hbimg.huaban.com/{key}")
                } else {
                    format!("http://huaban.com/pins/{pid}")
                };
                self.push(Entry::new(url(&link)?).with_name(Some(format!("{pid}.jpg"))));
                if self.full() {
                    return Ok(());
                }
            }
            if seen.len() - before < 40
                || seen.len() as u64 > count
                || page == self.options.max_pages
            {
                break;
            }
            let next = join(
                u,
                &format!(
                    "/v3/boards/{id}/pins?limit=40&max={last}&fields=pins:PIN%7Cboard:BOARD_DETAIL%7Ccheck"
                ),
            )?;
            pins = json(&self.request(&next, &headers, None, true)?.body)?["pins"].take();
        }
        Ok(())
    }

    pub(super) fn imaglr(&mut self, p: &Page) -> Result<()> {
        let data = super::attribute_json(required(
            rx!(r#"id=["']app["'][^>]*data-page="([^"]+)""#),
            &p.body,
        )?)?;
        let post = &data["props"]["post"]["data"];
        self.title = Some(format!(
            "{} - {}",
            field(&post["user"]["name"])?,
            leaf(&p.url)
        ));
        for item in rows(&post["media"]) {
            self.add(field(&item["media_url"])?)?;
            if self.full() {
                break;
            }
        }
        Ok(())
    }

    fn apple(&mut self, host: &str, id: &str, action: &str, payload: &Value) -> Result<Value> {
        if !rx!(r"^[a-z0-9.-]+\.icloud\.com$").is_match(host) {
            return Err(Error::Protocol);
        }
        let u = url(&format!("https://{host}/{id}/sharedstreams/{action}"))?;
        let mut headers = referer_headers(&url("https://www.icloud.com/sharedalbum/")?);
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        json(
            &self
                .request(&u, &headers, Some(payload.to_string()), false)?
                .body,
        )
    }
    pub(super) fn icloud(&mut self, u: &Url) -> Result<()> {
        let id = u.fragment().ok_or(Error::InvalidUrl)?;
        let mut host = "p135-sharedstreams.icloud.com".to_owned();
        let payload = json!({"streamCtag":null});
        let mut data = self.apple(&host, id, "webstream", &payload)?;
        if let Some(next) = data["X-Apple-MMe-Host"].as_str() {
            next.clone_into(&mut host);
            data = self.apple(&host, id, "webstream", &payload)?;
        }
        let owner = format!(
            "{} {}",
            data["userFirstName"].as_str().unwrap_or_default(),
            data["userLastName"].as_str().unwrap_or_default()
        );
        self.title = data["streamName"].as_str().map(|s| {
            if owner.trim().is_empty() {
                s.to_owned()
            } else {
                format!("{} - {s}", owner.trim())
            }
        });
        let mut photos = Vec::new();
        let mut request = json!({"photoGuids":[],"derivatives":{}});
        for photo in rows(&data["photos"]).take(self.options.max_items) {
            let guid = field(&photo["photoGuid"])?;
            let best = photo["derivatives"]
                .as_object()
                .and_then(|d| d.values().max_by_key(|v| number(&v["fileSize"])))
                .ok_or(Error::Protocol)?;
            let checksum = field(&best["checksum"])?;
            request["photoGuids"]
                .as_array_mut()
                .ok_or(Error::Protocol)?
                .push(json!(guid));
            request["derivatives"][guid] = json!([checksum]);
            photos.push((checksum, number(&best["fileSize"])));
        }
        if photos.is_empty() {
            return Err(Error::Empty);
        }
        let assets = self.apple(&host, id, "webasseturls", &request)?;
        for (checksum, len) in photos {
            let meta = &assets["items"][checksum];
            let link = url(&format!(
                "https://{}{}",
                field(&meta["url_location"])?,
                field(&meta["url_path"])?
            ))?;
            let name = url_name(leaf(&link));
            self.push(Entry::new(link).with_name(name).with_size(len));
        }
        Ok(())
    }

    pub(super) fn shack(&mut self, u: &Url) -> Result<()> {
        let id = leaf(u);
        let user = u.path().starts_with("/user/");
        let mut password = None;
        let (total, base) = if user {
            let usage = format!(
                "https://api.imageshack.com/v2/user/{id}/usage?hide_empty=false&show_private=true&show_hidden=false"
            );
            let meta = self.data(&url(&usage)?)?;
            (
                number(&meta["result"]["images_count"]),
                format!(
                    "https://api.imageshack.com/v2/user/{id}/images?hide_folder_images=false&hide_empty=false&show_private=true&show_hidden=false&"
                ),
            )
        } else {
            let base = format!("https://api.imageshack.com/v2/albums/{id}?");
            let mut probe = url(&format!("{base}limit=1&offset=0&password="))?;
            let meta = match self.data(&probe) {
                Err(Error::PasswordRequired) => {
                    let pw = self
                        .options
                        .password
                        .as_deref()
                        .ok_or(Error::PasswordRequired)?;
                    probe.set_query(Some("limit=1&offset=0"));
                    probe.query_pairs_mut().append_pair("password", pw);
                    password = Some(pw.to_owned());
                    self.data(&probe)?
                }
                r => r?,
            };
            (number(&meta["result"]["total"]), base)
        };
        let total = total.ok_or(Error::Protocol)?;
        if total == 0 {
            return Err(Error::NotFound);
        }
        for page in 0..self.options.max_pages {
            let mut next = url(&format!("{base}limit=200&offset={}", self.items.len()))?;
            next.query_pairs_mut()
                .append_pair("password", password.as_deref().unwrap_or_default());
            let data = self.data(&next)?;
            let before = self.items.len();
            for item in rows(&data["result"]["images"]) {
                let key = item["id"]
                    .as_str()
                    .map(str::to_owned)
                    .or_else(|| number(&item["id"]).map(|n| n.to_string()))
                    .ok_or(Error::Protocol)?;
                let owner = item["owner"]["username"].as_str();
                let album = item["album"]["title"].as_str();
                let prefix = match (owner, album) {
                    (Some(a), Some(b)) => Some(format!("{a} - {b}")),
                    _ => owner.or(album).map(str::to_owned),
                };
                let name = item["filename"].as_str().map(|s| {
                    prefix
                        .as_ref()
                        .map_or_else(|| s.to_owned(), |p| format!("{p}_{s}"))
                });
                let pack = if owner.is_some() && album.is_some() {
                    prefix
                } else {
                    Some(id.to_owned())
                };
                self.push(
                    Entry::new(url(&format!("https://imageshack.com/i/{key}"))?)
                        .with_name(name)
                        .with_size(number(&item["filesize"]))
                        .with_package(pack.clone())
                        .with_subdir(pack)
                        .with_password(password.clone()),
                );
                if self.full() {
                    return Ok(());
                }
            }
            if self.items.len() as u64 >= total
                || self.items.len() == before
                || rows(&data["result"]["images"]).count() < 200
                || page + 1 == self.options.max_pages
            {
                break;
            }
        }
        Ok(())
    }
}
