use super::*;
use std::collections::{HashSet, VecDeque};

fn header(v: &str) -> Result<HeaderValue> {
    HeaderValue::from_str(v).map_err(|_| Error::Protocol)
}
fn preload(body: &str) -> Result<Value> {
    let data = first(rx!(r"JSON\.parse\(decodeURIComponent\('([^']+)'\)\)"), body)
        .ok_or(Error::Protocol)?;
    json(&unescape(data))
}
impl Crawl<'_> {
    pub(super) fn cloudup(&mut self, u: &Url) -> Result<()> {
        let v = preload(&self.get(u)?.body)?;
        let title = v["title"].as_str();
        let video = title.is_some_and(|s| s.to_lowercase().starts_with("video stream - "));
        let key = leaf(u)?;
        self.package = title.map(|t| {
            format!(
                "{}{key}",
                rx!(r"share your \w+ with family and friends|share clips and home movies")
                    .replace_all(t, "")
            )
        });
        for (i, item) in rows(&v["items"])?
            .iter()
            .take(self.options.max_items)
            .enumerate()
        {
            let mut url = join(u, &format!("https://cloudup.com/{}", id(item)?))?;
            if video {
                if i >= self.options.max_pages {
                    break;
                }
                let media = preload(&self.get(&url)?.body)?;
                if let Some(src) = media["oembed_html"]
                    .as_str()
                    .and_then(|s| first(rx!(r#"<iframe[^>]+src=["']([^"']+)"#), s))
                {
                    url = join(&url, src)?;
                }
            }
            self.add(Entry::new(url));
        }
        Ok(())
    }

    pub(super) fn amazon(&mut self, u: &Url) -> Result<()> {
        let domain = u
            .host_str()
            .ok_or(Error::InvalidUrl)?
            .trim_start_matches("www.");
        let legacy = param(u, "s");
        let key = legacy
            .as_deref()
            .or_else(|| first(rx!(r"share/([a-z0-9_-]+)"), u.path()))
            .ok_or(Error::InvalidUrl)?;
        if !rx!("^[a-z0-9_-]+$").is_match(key) {
            return Err(Error::InvalidUrl);
        }
        let base = format!("https://www.{domain}/drive/v1");
        let path = first(rx!("&subfolderpath=(.+)"), u.as_str())
            .and_then(|p| STANDARD.decode(p).ok())
            .and_then(|v| String::from_utf8(v).ok())
            .unwrap_or_default();
        if !path.is_empty() {
            self.package = Some(path.replace('/', "_"));
        }
        let node = if let Some(n) = first(rx!("/folder/([^/&]+)"), u.path()) {
            n.to_owned()
        } else {
            let query = if legacy.is_some() {
                "customerId=0&ContentType=JSON&asset=ALL".to_owned()
            } else {
                format!(
                    "shareId={key}&resourceVersion=V2&ContentType=JSON&asset=ALL&_t={}",
                    chrono::Utc::now().timestamp_millis()
                )
            };
            let root = json(
                &self
                    .get(&join(u, &format!("{base}/shares/{key}?{query}"))?)?
                    .body,
            )?;
            if root["message"]
                .as_str()
                .is_some_and(|m| m.starts_with("ShareId does not exist") || m.starts_with("Due to"))
            {
                return Err(Error::NotFound);
            }
            let info = &root["nodeInfo"];
            if info["kind"] == "FILE" {
                return self.amazon_item(u, key, &path, info);
            }
            id(&info["id"])?
        };
        for page in 0..self.options.max_pages {
            let api = join(
                u,
                &format!(
                    "{base}/nodes/{node}/children?asset=ALL&tempLink=true&limit=200&sort=%5B%27kind+DESC%27%2C+%27name+ASC%27%5D&searchOnFamily=false&shareId={key}&offset={}&resourceVersion=V2&ContentType=JSON&_t={}",
                    page.saturating_mul(200),
                    chrono::Utc::now().timestamp_millis()
                ),
            )?;
            let v = json(&self.get(&api)?.body)?;
            let children = rows(&v["data"])?;
            for child in children {
                self.amazon_item(u, key, &path, child)?;
                if self.full() {
                    return Ok(());
                }
            }
            if children.len() < 200 {
                break;
            }
        }
        Ok(())
    }

    fn amazon_item(&mut self, u: &Url, key: &str, path: &str, v: &Value) -> Result<()> {
        let name = id(&v["name"])?;
        let entry = if v["kind"] == "FILE" {
            let url = join(u, v["tempLink"].as_str().ok_or(Error::Unsupported)?)?;
            Entry::new(url)
                .with_name(Some(name))
                .with_size(number(&v["contentProperties"]["size"]))
        } else {
            let encoded = STANDARD.encode(format!("{path}/{name}"));
            Entry::new(join(
                u,
                &format!(
                    "/clouddrive/share/{key}/folder/{}&subfolderpath={encoded}",
                    id(&v["id"])?
                ),
            )?)
        };
        self.add(entry.with_subdir(Some(path.to_owned())));
        Ok(())
    }

    pub(super) fn cloud(&mut self, u: &Url) -> Result<()> {
        let token = param(u, "guestToken").ok_or(Error::NotFound)?;
        let login = param(u, "loginName").ok_or(Error::NotFound)?;
        let body = self.get(u)?.body;
        let mut headers = HeaderMap::new();
        let version = first(rx!(r#""version"\s*:\s*"([^"]+)""#), &body).ok_or(Error::Protocol)?;
        headers.insert(
            "x-ui-app",
            header(&format!("1&1access.web.onlinespeichernebula/{version}"))?,
        );
        if let Some(script) = first(rx!(r#"src="(cloud-app[^"]+\.js[^"]*)""#), &body) {
            let js = self.get(&join(u, script)?)?.body;
            if let Some(key) = first(rx!(r#"X-UI-API-KEY"\s*:.*?:"([^"]+)""#), &js) {
                headers.insert("x-ui-api-key", header(key)?);
            }
        }
        let info = join(
            u,
            &format!(
                "/restfs/guest/{login}/share/external/shareinfo?option=thumbnails&option=metadata&option=displayresource&option=props"
            ),
        )?;
        checked(self.web.page_with_headers(Method::Get, &info, &headers)?)?;
        let base = format!("/ngcloud/restfs/guest/{login}/share/{token}");
        let mut queue = VecDeque::from([("/resourceAlias/ROOT".to_owned(), String::new())]);
        let mut seen = HashSet::new();
        for _ in 0..self.options.max_pages {
            let Some((resource, path)) = queue.pop_front() else {
                break;
            };
            let api = join(
                u,
                &format!(
                    "{base}{resource}?option=shares&option=download&option=thumbnails&option=metadata&option=props&option=displayresource&sort=ui:meta:user.created-a,name-a-i&option=props&length=1000&offset=0"
                ),
            )?;
            let mut p = self.web.page_with_headers(Method::Get, &api, &headers)?;
            if p.status == 401 {
                let pin = self
                    .options
                    .password
                    .as_deref()
                    .ok_or(Error::PasswordRequired)?;
                headers.insert(
                    "authorization",
                    header(&format!(
                        "Basic {}",
                        STANDARD.encode(format!("{token}:{pin}"))
                    ))?,
                );
                p = self.web.page_with_headers(Method::Get, &api, &headers)?;
                if p.status == 401 {
                    return Err(Error::PasswordRequired);
                }
            }
            let data = json(&checked(p)?.body)?;
            let fs = &data["ui:fs"];
            let name = id(&fs["name"])?;
            if self.package.is_none() {
                self.package = Some(name.clone());
            }
            for child in rows(&fs["children"])? {
                let detail = &child["ui:fs"];
                if detail["resourceType"] == "file" {
                    let target = join(u, &id(&child["ui:link"]["downloadURI"])?)?;
                    self.add(
                        listings::file(target, detail)
                            .with_subdir(Some(path.clone()))
                            .with_package(Some(name.clone())),
                    );
                    if self.full() {
                        return Ok(());
                    }
                } else if detail["resourceType"] == "container"
                    && detail["downloadURI"] != "ROOT"
                    && queue.len() < self.options.max_pages
                {
                    let uri = id(&detail["resourceURI"])?;
                    let uri = uri.trim_start_matches('.');
                    let next = if uri.starts_with("/resource") {
                        uri.to_owned()
                    } else {
                        format!("/resource/{uri}")
                    };
                    if seen.insert(next.clone()) {
                        queue.push_back((next, format!("{path}/{name}")));
                    }
                }
            }
        }
        Ok(())
    }
}
