use super::{
    Entry, Error, Folder, HeaderMap, HeaderValue, Method, Url, Value, Web, checked, decode,
    endpoint, first, get, header, rx, size,
};

pub(super) fn json(body: &str) -> Result<Value, Error> {
    serde_json::from_str(body).map_err(|_| Error::Protocol)
}
pub(super) fn field(v: &Value, key: &str) -> Result<String, Error> {
    let val = &v[key];
    val.as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| val.as_u64().map(|n| n.to_string()))
        .ok_or(Error::Protocol)
}
pub(super) fn bytes(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}
fn array<'a>(v: &'a Value, key: &str) -> Result<&'a [Value], Error> {
    v[key].as_array().map(Vec::as_slice).ok_or(Error::Protocol)
}
fn file(url: Url, v: &Value, name: &str, len: &str) -> Result<Entry, Error> {
    Ok(Entry::new(url)
        .with_name(Some(field(v, name)?))
        .with_size(bytes(&v[len])))
}
fn fetch(web: &mut Web<'_>, raw: &str) -> Result<Value, Error> {
    json(&get(web, &endpoint(raw)?)?.body)
}
fn header_value(s: &str) -> Result<HeaderValue, Error> {
    HeaderValue::from_str(s).map_err(|_| Error::Protocol)
}

impl Folder<'_> {
    pub(super) fn mocha(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        let base = format!("https://api.mocha.my/api/shares/{}", self.id());
        let dl = format!("https://mocha.my/dl/{}", self.id());
        let data = fetch(web, &base)?;
        let share = &data["share"];
        if share["isActive"] != true {
            return Err(Error::NotFound);
        }
        if share["isFolder"] != true {
            self.add(file(endpoint(&dl)?, share, "originalName", "fileSize")?);
            return Ok(());
        }
        self.package = Some(field(share, "folderName")?);
        let mut url = endpoint(&format!("{base}/folder"))?;
        let mut pass = None;
        if share["passwordProtected"] == true {
            let pw = self.password()?;
            let mut h = HeaderMap::new();
            h.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            let page = web.page_with_headers(
                Method::Post(serde_json::json!({"password":pw}).to_string()),
                &endpoint(&format!("{base}/verify-password"))?,
                &h,
            )?;
            if matches!(page.status, 400 | 401 | 403) {
                return Err(Error::PasswordRequired);
            }
            let token = field(&json(&checked(page)?.body)?, "accessToken")?;
            url.query_pairs_mut().append_pair("accessToken", &token);
            pass = Some(pw.to_owned());
        }
        let listing = json(&get(web, &url)?.body)?;
        for v in array(&listing, "entries")?
            .iter()
            .take(self.options.max_items)
        {
            let url = endpoint(&format!("{dl}/{}", field(v, "id")?))?;
            let mut dir = field(share, "folderName")?;
            if let Some((prefix, _)) = v["path"].as_str().and_then(|s| s.rsplit_once('/')) {
                dir.push('/');
                dir.push_str(prefix);
            }
            self.add(
                file(url, v, "fileName", "fileSize")?
                    .with_subdir(Some(dir.clone()))
                    .with_package(Some(dir))
                    .with_password(pass.clone()),
            );
        }
        Ok(())
    }
    pub(super) fn rootz(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        let data = fetch(
            web,
            &format!("https://www.rootz.so/api/folders/share/{}", self.id()),
        )?;
        self.package = Some(field(&data["data"]["folder"], "name")?);
        for v in array(&data["data"], "files")?
            .iter()
            .take(self.options.max_items)
        {
            self.add(file(
                endpoint(&format!("https://www.rootz.so/d/{}", field(v, "short_id")?))?,
                v,
                "name",
                "size",
            )?);
        }
        Ok(())
    }
    pub(super) fn picdrop(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        let (user, key) = self
            .url
            .path()
            .trim_start_matches('/')
            .split_once('/')
            .ok_or(Error::InvalidUrl)?;
        self.package = Some(format!("{user} - {key}"));
        let album = endpoint(&format!("https://www.picdrop.com/{user}/{key}"))?;
        let base = endpoint(&format!(
            "https://www.picdrop.com/api/content/{user}:{key}/files?limit=500"
        ))?;
        web.seed_domain("picdrop.com", "wp-wpml_current_language", "en");
        let mut url = base.clone();
        for _ in 0..self.options.max_pages {
            let data = json(&get(web, &url)?.body)?;
            let before = self.items.len();
            for v in array(&data, "files")? {
                let mut link = album.clone();
                link.query_pairs_mut()
                    .append_pair("file", &field(v, "key")?);
                self.add(file(link, v, "name", "size")?);
                if self.full() {
                    return Ok(());
                }
            }
            let Some(cursor) = data["lastSortKey"].as_str().filter(|s| !s.is_empty()) else {
                break;
            };
            if self.items.len() == before || data["hasMore"] == false {
                break;
            }
            url = base.clone();
            url.query_pairs_mut().append_pair("lastSortKey", cursor);
        }
        Ok(())
    }
    pub(super) fn pan(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        let key = self.id().to_owned();
        let parent = self
            .url
            .fragment()
            .and_then(|s| s.split_once('='))
            .map(|(_, id)| id.to_owned());
        let mut initial = None;
        let mut password = None;
        if parent.is_none() {
            let page = get(web, &self.url)?;
            let props = json(
                first(
                    rx!(r"window\.g_initialProps\s*=\s*(\{.*?\})\s*;"),
                    &page.body,
                )
                .ok_or(Error::Protocol)?,
            )?;
            let share = &props["res"]["data"];
            self.package = Some(field(share, "ShareName")?);
            if share["HasPwd"] == true {
                password = Some(self.password()?.to_owned());
            } else {
                initial = Some(props["reslist"].clone());
            }
        } else {
            self.package = Some(self.url.path().to_owned());
            password.clone_from(&self.options.password);
        }
        for page in 1..=self.options.max_pages {
            let data = if let Some(list) = initial.take() {
                list
            } else {
                let mut url = endpoint(
                    "https://www.123pan.com/a/api/share/get?limit=100&next=1&orderBy=file_name&orderDirection=asc",
                )?;
                url.query_pairs_mut().append_pair("shareKey", &key);
                if let Some(pw) = &password {
                    url.query_pairs_mut().append_pair("SharePwd", pw);
                }
                url.query_pairs_mut()
                    .append_pair("ParentFileId", parent.as_deref().unwrap_or("0"))
                    .append_pair("Page", &page.to_string())
                    .append_pair("event", "homeListFile")
                    .append_pair("operateType", "4");
                json(&get(web, &url)?.body)?
            };
            if bytes(&data["code"]) == Some(5103) {
                return Err(Error::PasswordRequired);
            }
            let entries = array(&data["data"], "InfoList")?;
            let before = self.items.len();
            for v in entries {
                let id = field(v, "FileId")?;
                let name = field(v, "FileName")?;
                let folder = bytes(&v["Type"]) != Some(0);
                let kind = if folder { "folderID" } else { "fileID" };
                let url = endpoint(&format!("https://www.123pan.com/s/{key}#{kind}={id}"))?;
                let path = self
                    .package
                    .as_ref()
                    .filter(|s| parent.is_none() && **s != name);
                let entry = if folder {
                    Entry::new(url).with_subdir(Some(
                        path.map_or_else(|| name.clone(), |p| format!("{p}/{name}")),
                    ))
                } else {
                    file(url, v, "FileName", "Size")?.with_subdir(path.cloned())
                };
                self.add(entry.with_password(password.clone()));
                if self.full() {
                    return Ok(());
                }
            }
            if entries.len() < 100 || before == self.items.len() {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn uploadg(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        let page = get(web, &self.url)?;
        let data = json(
            first(
                rx!(r"window\.bootstrapData\s*=\s*(\{.*?\})\s*;"),
                &page.body,
            )
            .ok_or(Error::Protocol)?,
        )?;
        let loader = &data["loaders"]["shareableLinkPage"];
        let entry = &loader["link"]["entry"];
        if !entry["deleted_at"].is_null() {
            return Err(Error::NotFound);
        }
        let mut children = loader["folderChildren"].clone();
        if children.as_object().is_none_or(serde_json::Map::is_empty) {
            self.add(file(self.url.clone(), entry, "name", "file_size")?);
            return Ok(());
        }
        self.package = Some(field(entry, "name")?);
        for n in 1..=self.options.max_pages {
            let before = self.items.len();
            for v in array(&children, "data")? {
                let mut link = self.url.clone();
                link.set_fragment(Some(&format!("jd-file={}", field(v, "id")?)));
                self.add(file(link, v, "name", "file_size")?);
                if self.full() {
                    return Ok(());
                }
            }
            if before == self.items.len()
                || n == self.options.max_pages
                || bytes(&children["last_page"]).is_none_or(|last| n as u64 >= last)
                || bytes(&children["total"]).is_some_and(|total| self.items.len() as u64 >= total)
            {
                break;
            }
            let hash = field(&loader["link"], "hash")?;
            let path = format!(
                "/api/v1/shareable-links/{hash}?loader=shareableLinkPage&page={}&order=updated_at:desc",
                n + 1
            );
            let url = page.url.join(&path).map_err(|_| Error::Protocol)?;
            let cookie = web.cookies().header_for(&url).ok_or(Error::Protocol)?;
            let token = first(
                rx!(r"(?:^|;\s*)XSRF-TOKEN=([^;]+)"),
                cookie.to_str().map_err(|_| Error::Protocol)?,
            )
            .ok_or(Error::Protocol)?;
            let mut h = HeaderMap::new();
            h.insert("x-xsrf-token", header_value(token)?);
            let next = checked(web.page_with_headers(Method::Get, &url, &h)?)?;
            children = json(&next.body)?["folderChildren"].take();
        }
        Ok(())
    }
}

fn timestamp() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

impl Folder<'_> {
    pub(super) fn u115(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        web.seed_domain("115.com", "lang", "en");
        let mut p = get(web, &self.url)?;
        if p.url.path() == "/lb/"
            || rx!(r"文件夹提取码不存在|文件拥有者未分享该文件夹").is_match(&p.body)
        {
            return Err(Error::NotFound);
        }
        if p.body.contains("file-box pickcode file-lock") {
            let body = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("pass", self.password()?)
                .finish();
            p = checked(web.page(Method::Post(body), &self.url)?)?;
            if p.body.contains("file-box pickcode file-lock") {
                return Err(Error::PasswordRequired);
            }
        }
        self.package = Some(decode(
            first(
                rx!(r#"tp-folder["']></i>\s*<span class=["']file-name["']>([^<]+)"#),
                &p.body,
            )
            .or_else(|| first(rx!(r"desc:'分享好资源\|\s*(.*?) http://"), &p.body))
            .unwrap_or("Untitled"),
        ));
        let api = first(rx!(r"var UAPI\s*=\s*\{([^}]+)"), &p.body).ok_or(Error::Protocol)?;
        let aid = first(rx!(r"aid:\s*Number\('(\d+)"), api).ok_or(Error::Protocol)?;
        let cid = first(rx!(r"cid:\s*Number\('(\d+)"), api).ok_or(Error::Protocol)?;
        let uid = first(rx!(r"user_id:\s*Number\('(\d+)"), api).ok_or(Error::Protocol)?;
        let url = endpoint(&format!(
            "https://web.api.115.com/folder/file?aid={aid}&cid={cid}&user_id={uid}&offset=0&limit=1000&_t={}",
            timestamp() % 100_000_000
        ))?;
        let mut h = HeaderMap::new();
        h.insert(
            header::REFERER,
            HeaderValue::from_static(
                "https://web.api.115.com/bridge.html?namespace=UAPI&api=DataAPI",
            ),
        );
        let data = json(&checked(web.page_with_headers(Method::Get, &url, &h)?)?.body)?;
        if bytes(&data["count"]) == Some(0) {
            return Err(Error::NotFound);
        }
        let rows = data["data"]
            .as_array()
            .or_else(|| data["files"].as_array())
            .or_else(|| data.as_array())
            .ok_or(Error::Protocol)?;
        for row in rows.iter().take(self.options.max_items) {
            let url = endpoint(&format!(
                "https://115.com/file/{}",
                field(row, "pick_code")?
            ))?;
            self.add(
                Entry::new(url)
                    .with_name(Some(field(row, "file_name")?))
                    .with_size(size(&field(row, "file_size")?, None)),
            );
        }
        Ok(())
    }
    pub(super) fn uloz(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        if !self.url.path().starts_with("/folder/") {
            let response = web
                .api
                .get(&self.url, &HeaderMap::new(), None)
                .map_err(|_| Error::Network)?;
            if let Some(delay) = crate::retry::response_delay(&response) {
                return Err(Error::RateLimited(Some(std::time::Duration::from_secs(
                    delay,
                ))));
            }
            if response.status() == http::StatusCode::TOO_MANY_REQUESTS {
                return Err(Error::RateLimited(None));
            }
            let target = crate::hostweb::redirect(response.status(), response.headers(), &self.url)
                .ok_or(Error::NotFound)??;
            self.add(Entry::new(endpoint(target.as_str())?));
            return Ok(());
        }
        let path = self
            .url
            .path()
            .split("/name/")
            .next()
            .ok_or(Error::InvalidUrl)?;
        let ids = first(rx!(r"^/folder/([a-z0-9/]+)"), path)
            .ok_or(Error::InvalidUrl)?
            .trim_end_matches('/')
            .to_owned();
        let root = ids.split('/').next().ok_or(Error::InvalidUrl)?;
        let id = ids.rsplit('/').next().ok_or(Error::InvalidUrl)?;
        let base = format!("https://apis.uloz.to/v5/folder/{id}");
        let mut h = HeaderMap::new();
        if let Ok(token) = std::env::var("JD_ULOZ_AUTH_TOKEN") {
            h.insert("x-auth-token", header_value(&token)?);
        }
        let info = endpoint(&format!(
            "{base}/parents-up-to/{root}?cacheBusting={}",
            timestamp()
        ))?;
        let data = json(&checked(web.page_with_headers(Method::Get, &info, &h)?)?.body)?;
        let name = field(&data["folder"], "name")?;
        self.package = Some(name.clone());
        let mut password = None;
        if data["folder"]["is_password_protected"] == true {
            let pw = self.password()?;
            h.insert("x-password", header_value(pw)?);
            password = Some(pw.to_owned());
        }
        for (kind, key, depth) in [("file", "items", ""), ("folder", "subfolders", "&depth=1")] {
            for n in 0..self.options.max_pages {
                let offset = n.saturating_mul(50);
                let url = endpoint(&format!(
                    "{base}/{kind}-list?sort=-created&offset={offset}&limit=50{depth}&cacheBusting={}",
                    timestamp()
                ))?;
                let p = web.page_with_headers(Method::Get, &url, &h)?;
                if p.status == 403 && password.is_some() {
                    return Err(Error::PasswordRequired);
                }
                let data = json(&checked(p)?.body)?;
                let rows = array(&data, key)?;
                let before = self.items.len();
                for row in rows {
                    let entry = if kind == "folder" {
                        let link = endpoint(&format!(
                            "https://ulozto.net/folder/{ids}/{}",
                            field(row, "slug")?
                        ))?;
                        Entry::new(link)
                            .with_subdir(Some(format!("{name}/{}", field(row, "name")?)))
                    } else {
                        let path = field(row, "url")?;
                        if !path.starts_with('/') {
                            return Err(Error::Protocol);
                        }
                        file(
                            endpoint(&format!("https://uloz.to{path}"))?,
                            row,
                            "name",
                            "filesize",
                        )?
                        .with_subdir(Some(name.clone()))
                    };
                    self.add(entry.with_password(password.clone()));
                    if self.full() {
                        return Ok(());
                    }
                }
                if rows.len() < 50 || self.items.len() == before {
                    break;
                }
            }
        }
        Ok(())
    }
}
