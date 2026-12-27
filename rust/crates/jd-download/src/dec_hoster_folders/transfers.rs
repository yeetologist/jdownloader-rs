use super::{
    Entry, Error, Folder, HashSet, HeaderMap, HeaderValue, Method, Url, Value, Web, checked,
    decode, endpoint, field, files, first, form, get, header, json, json_body, json_post, number,
    required, rx, selected, site_host, string,
};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};

fn value(s: &str) -> Result<HeaderValue, Error> {
    HeaderValue::from_str(s).map_err(|_| Error::Protocol)
}
fn inertia(body: &str) -> Result<Value, Error> {
    let data =
        json_body(first(rx!(r#"data-page="app"[^>]*>(.*?)</script>"#), body).unwrap_or(body))?;
    if field(&data, "component").is_some_and(|v| v.starts_with("errors/")) {
        return Err(Error::NotFound);
    }
    Ok(data)
}

fn unlock(
    web: &mut Web<'_>,
    url: &Url,
    version: Option<&str>,
    password: &str,
) -> Result<Value, Error> {
    let mut headers = HeaderMap::new();
    headers.insert("x-inertia", value("true")?);
    headers.insert("x-requested-with", value("XMLHttpRequest")?);
    headers.insert(header::ACCEPT, value("text/html, application/xhtml+xml")?);
    if let Some(v) = version {
        headers.insert("x-inertia-version", value(v)?);
    }
    if let Some(cookies) = web.cookies().header_for(url)
        && let Ok(raw) = cookies.to_str()
        && let Some(token) = raw
            .split(';')
            .find_map(|s| s.trim().strip_prefix("XSRF-TOKEN="))
    {
        headers.insert(
            "x-xsrf-token",
            value(&percent_encoding::percent_decode_str(token).decode_utf8_lossy())?,
        );
    }
    let p = web.page_with_headers(Method::Post(form("password", password)), url, &headers)?;
    if matches!(p.status, 401 | 403 | 422) {
        return Err(Error::PasswordRequired);
    }
    inertia(&checked(p)?.body)
}

impl Folder<'_> {
    pub(super) fn transfer(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        match self.site {
            "swisstransfer.com" if self.url.path().starts_with("/dl/") => self.inertia(web),
            "swisstransfer.com" => self.swiss(web),
            "wetransfer.com" if self.url.path().starts_with("/board/") => self.board(web),
            "wetransfer.com" => self.we_transfer(web),
            "transfer.it" => self.transfer_it(web),
            "xgf.nu" => {
                let response = web
                    .api
                    .get(&self.url, &HeaderMap::new(), None)
                    .map_err(|_| Error::Network)?;
                if let Some(secs) = crate::retry::response_delay(&response) {
                    return Err(Error::RateLimited(Some(std::time::Duration::from_secs(
                        secs,
                    ))));
                }
                match response.status().as_u16() {
                    404 | 410 => return Err(Error::NotFound),
                    429 => return Err(Error::RateLimited(None)),
                    _ => {}
                }
                let next =
                    crate::hostweb::redirect(response.status(), response.headers(), &self.url)
                        .ok_or(Error::Empty)??;
                if site_host(&next) != Some("gigafile.nu") {
                    return Err(Error::Restricted);
                }
                self.add(Entry::new(next));
                Ok(())
            }
            _ => self.giga(web),
        }
    }

    fn giga(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        let b = get(web, &self.url)?.body;
        self.package = Some(self.id().to_owned());
        let names=rx!(r#"class="matomete_file_name[^"]*"[^>]*>(?:\s*<span[^>]*"unchecked_filename_filter"[^<]*</span>)?\s*([^<]*?)\s*</span>"#).captures_iter(&b).map(|c|decode(&c[1])).collect::<Vec<_>>();
        let mut downloads = std::collections::HashMap::new();
        for c in rx!(r"download\('([^']+)'[^>]*>\s*([^<]+)<").captures_iter(&b) {
            downloads.insert(c[1].to_owned(), decode(c[2].trim()));
        }
        if let Some(raw) = first(rx!(r"var files\s*=\s*(\[.*?\]);"), &b) {
            let data = json_body(raw)?;
            let list = data.as_array().ok_or(Error::Protocol)?;
            for (i, f) in list.iter().enumerate() {
                let id = required(f, "file")?;
                let name = names
                    .get(i)
                    .filter(|s| names.len() == list.len() && !s.is_empty())
                    .or_else(|| downloads.get(id))
                    .cloned()
                    .unwrap_or_else(|| id.to_owned());
                self.add(
                    Entry::new(selected(&self.url, id))
                        .with_name(Some(name))
                        .with_size(number(&f["size"])),
                );
            }
        }
        if self.items.is_empty() {
            let id = first(rx!(r#"var file\s*=\s*"([^"]+)"#), &b).ok_or(Error::NotFound)?;
            let name = first(rx!(r#"matomete_zip_filename"[^>]*>\s*([^<]+)"#), &b)
                .map(|s| decode(s.trim()))
                .or_else(|| downloads.remove(id))
                .unwrap_or_else(|| format!("{id}.zip"));
            let len = first(rx!(r"var size\s*=\s*(\d+);"), &b).and_then(|s| s.parse().ok());
            self.add(
                Entry::new(selected(&self.url, id))
                    .with_name(Some(name))
                    .with_size(len),
            );
        }
        Ok(())
    }

    fn inertia(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        let url = endpoint(&format!("https://www.swisstransfer.com/dl/{}", self.id()))?;
        let mut data = inertia(&get(web, &url)?.body)?;
        if data["props"]["transfer"].is_null() {
            let pw = self
                .options
                .password
                .as_deref()
                .ok_or(Error::PasswordRequired)?;
            data = unlock(web, &url, field(&data, "version"), pw)?;
        }
        let transfer = &data["props"]["transfer"];
        if transfer.is_null() {
            return Err(Error::PasswordRequired);
        }
        if files(transfer)?.is_empty()
            || transfer["expires_at"]
                .as_i64()
                .is_some_and(|t| t > 0 && t < chrono::Utc::now().timestamp())
        {
            return Err(Error::NotFound);
        }
        self.package = Some(
            field(transfer, "title")
                .or_else(|| field(transfer, "message"))
                .unwrap_or_else(|| self.id())
                .trim()
                .to_owned(),
        );
        for f in files(transfer)? {
            let path = field(f, "path").unwrap_or_default();
            let (dir, name) = path
                .rsplit_once('/')
                .map_or((None, path), |(d, n)| (Some(d.to_owned()), n));
            self.add(
                Entry::new(selected(&url, required(f, "id")?))
                    .with_name(Some(name.to_owned()))
                    .with_subdir(dir)
                    .with_size(number(&f["size"]))
                    .with_password(self.options.password.clone()),
            );
        }
        Ok(())
    }

    fn swiss(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        let url = endpoint(&format!(
            "https://www.swisstransfer.com/api/links/{}",
            self.id()
        ))?;
        let mut headers = HeaderMap::new();
        if let Some(pw) = &self.options.password {
            headers.insert(header::AUTHORIZATION, value(&STANDARD.encode(pw))?);
        }
        let p = web.page_with_headers(Method::Get, &url, &headers)?;
        if matches!(p.status, 401 | 403) {
            return Err(Error::PasswordRequired);
        }
        let root = json_body(&checked(p)?.body)?;
        let data = &root["data"];
        match field(data, "type") {
            Some("need_password" | "wrong_password") => return Err(Error::PasswordRequired),
            Some("expired") => return Err(Error::NotFound),
            _ => {}
        }
        if !data["deletedDate"].is_null()
            || field(data, "expiredDate")
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .is_some_and(|t| t < chrono::Utc::now())
        {
            return Err(Error::NotFound);
        }
        let credit = data["downloadCounterCredit"].as_i64().unwrap_or(i64::MAX);
        if credit <= 0 {
            return Err(Error::Restricted);
        }
        let container = &data["container"];
        self.package = Some(
            field(container, "message")
                .unwrap_or_else(|| self.id())
                .trim()
                .to_owned(),
        );
        if i64::try_from(files(container)?.len()).is_ok_and(|n| n > credit) {
            let name = format!("swisstransfer_{}.zip", required(data, "containerUUID")?);
            self.add(
                Entry::new(selected(&self.url, "zip"))
                    .with_name(Some(name))
                    .with_size(number(&container["sizeUploaded"]))
                    .with_password(self.options.password.clone()),
            );
        } else {
            for f in files(container)? {
                let len =
                    number(&f["fileSizeInBytes"]).or_else(|| number(&f["receivedSizeInBytes"]));
                self.add(
                    Entry::new(selected(&self.url, required(f, "UUID")?))
                        .with_name(Some(required(f, "fileName")?.to_owned()))
                        .with_size(len)
                        .with_subdir(field(f, "path").map(str::to_owned))
                        .with_password(self.options.password.clone()),
                );
            }
        }
        Ok(())
    }

    fn board(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        let mut headers = HeaderMap::new();
        headers.insert(header::USER_AGENT, value("okhttp/3.12.0")?);
        headers.insert(header::ACCEPT, value("application/json, text/plain, */*")?);
        let auth = endpoint("https://api.wetransfermobile.com/v1/authorize")?;
        let data = json_body(
            &checked(json_post(
                web,
                &auth,
                &json!({"device_token":"wt-android-"}),
                headers.clone(),
            )?)?
            .body,
        )?;
        headers.insert(
            header::AUTHORIZATION,
            value(&format!("Bearer {}", required(&data, "token")?))?,
        );
        let id = self.id().to_owned();
        let base = format!("https://api.wetransfermobile.com/v2/mobile/collections/{id}");
        let mut url = endpoint(&base)?;
        let mut total = 0;
        for page in 0..self.options.max_pages {
            web.check()?;
            let p = checked(web.page_with_headers(Method::Get, &url, &headers)?)?;
            let data = json_body(&p.body)?;
            let list = if page == 0 {
                total = number(&data["total_items"]).ok_or(Error::Protocol)?;
                self.package = Some(required(&data, "name")?.to_owned());
                &data["items"]
            } else {
                &data
            };
            let before = self.items.len();
            for f in list.as_array().ok_or(Error::Protocol)? {
                let file = string(&f["id"])?;
                let child = endpoint(&format!("https://collect.wetransfer.com/board/{id}/{file}"))?;
                self.add(
                    Entry::new(child)
                        .with_name(Some(required(f, "name")?.to_owned()))
                        .with_size(number(&f["size"])),
                );
            }
            if self.full() || self.items.len() - before < 20 || self.items.len() as u64 >= total {
                break;
            }
            url = endpoint(&format!("{base}/items?offset={}", self.items.len()))?;
        }
        Ok(())
    }

    fn we_transfer(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        web.seed_domain("wetransfer.com", "wt_tandc", "20240117%3A1");
        web.seed_domain("wetransfer.com", "wt_lang", "en");
        let page = web.page(Method::Get, &self.url)?;
        if page.status == 503 || site_host(&page.url) != Some("wetransfer.com") {
            return Err(Error::NotFound);
        }
        let p = checked(page)?;
        let parts = p.url.path().split('/').collect::<Vec<_>>();
        let (id, recipient, hash) = match parts.as_slice() {
            ["", "downloads", id, r, hash] => (*id, Some(*r), *hash),
            ["", "downloads", id, hash] => (*id, None, *hash),
            _ => return Err(Error::NotFound),
        };
        let mut post = json!({"security_hash":hash});
        if let Some(r) = recipient {
            post["recipient_id"] = json!(r);
        }
        if let Some(pw) = &self.options.password {
            post["password"] = json!(pw);
        }
        let mut headers = HeaderMap::new();
        headers.insert(header::ACCEPT, value("application/json")?);
        headers.insert(header::ORIGIN, value("https://wetransfer.com")?);
        headers.insert("x-requested-with", value("XMLHttpRequest")?);
        if let Some(csrf) = first(
            rx!(r#"name\s*=\s*"csrf-token"\s*content\s*=\s*"([^"]+)""#),
            &p.body,
        ) {
            headers.insert("x-csrf-token", value(csrf)?);
        }
        let url = p
            .url
            .join(&format!("/api/v4/transfers/{id}/prepare-download"))
            .map_err(|_| Error::Protocol)?;
        let response = json_post(web, &url, &post, headers)?;
        if response.status == 404 {
            return Err(Error::NotFound);
        }
        let data = json_body(&response.body)?;
        if data["message"] == "invalid_transfer_password"
            || data["password_protected"] == true
                && (response.status != 200 || data["items"].is_null())
        {
            return Err(Error::PasswordRequired);
        }
        if data["state"] != "downloadable" {
            return Err(Error::NotFound);
        }
        let short = if self.url.path().starts_with("/downloads/") {
            field(&data, "shortened_url").and_then(|s| s.rsplit('/').next())
        } else {
            Some(self.id())
        }
        .map(str::to_owned);
        self.package = Some(
            field(&data, "display_name")
                .or_else(|| field(&data, "recommended_filename"))
                .or(short.as_deref())
                .or_else(|| field(&data, "id"))
                .unwrap_or(id)
                .to_owned(),
        );
        for f in data["items"].as_array().ok_or(Error::Protocol)? {
            let path = required(f, "name")?;
            let (dir, name) = path.rsplit_once('/').map_or((None, path), |(d, n)| {
                (Some(format!("{}/{d}", short.as_deref().unwrap_or(id))), n)
            });
            self.add(
                Entry::new(selected(&p.url, required(f, "id")?))
                    .with_name(Some(name.to_owned()))
                    .with_size(number(&f["size"]))
                    .with_package(dir.clone())
                    .with_subdir(dir)
                    .with_password(self.options.password.clone()),
            );
        }
        Ok(())
    }
    fn transfer_it(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        let id = self.id().to_owned();
        let info = command(web, None, &json!({"a":"xi","xh":id}))?;
        let pw = &info["pw"];
        if !pw.is_null() && pw != false && pw != "0" && pw != 0 && pw != "" {
            return Err(if self.options.password.is_some() {
                Error::Unsupported
            } else {
                Error::PasswordRequired
            });
        }
        self.package = field(&info, "t")
            .and_then(|s| URL_SAFE_NO_PAD.decode(s.trim_end_matches('=')).ok())
            .and_then(|b| String::from_utf8(b).ok())
            .filter(|s| !s.trim().is_empty())
            .or_else(|| Some(id.clone()));
        let data = command(web, Some(&id), &json!({"a":"f","c":1,"r":1}))?;
        let nodes = data["f"].as_array().ok_or(Error::Protocol)?;
        let mut parents = std::collections::HashMap::new();
        for node in nodes {
            parents.insert(required(node, "h")?, field(node, "p"));
        }
        for node in nodes.iter().filter(|n| n["t"] == 0) {
            let handle = required(node, "h")?;
            let mut visited = HashSet::new();
            let mut path = vec![];
            let mut next = field(node, "p");
            while let Some(parent) = next
                && visited.insert(parent)
                && let Some(p) = parents.get(parent)
            {
                path.push(parent);
                next = *p;
            }
            path.reverse();
            let dir = (!path.is_empty()).then(|| path.join("/"));
            self.add(
                Entry::new(selected(&self.url, handle))
                    .with_name(Some(handle.to_owned()))
                    .with_size(number(&node["s"]))
                    .with_package(path.last().map(|s| (*s).to_owned()))
                    .with_subdir(dir),
            );
            if self.full() {
                break;
            }
        }
        Ok(())
    }
}

fn command(web: &mut Web<'_>, id: Option<&str>, cmd: &Value) -> Result<Value, Error> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let mut url = endpoint(&format!(
        "https://bt7.api.mega.co.nz/cs?id={}&v=3&domain=transferit",
        SEQ.fetch_add(1, Ordering::Relaxed)
    ))?;
    if let Some(id) = id {
        url.query_pairs_mut().append_pair("x", id);
    }
    let data = json_body(&checked(json_post(web, &url, &json!([cmd]), HeaderMap::new())?)?.body)?;
    let result = data.get(0).unwrap_or(&data);
    match result.as_i64().or_else(|| result["e"].as_i64()) {
        Some(-8 | -9 | -16) => Err(Error::NotFound),
        Some(-14) => Err(Error::PasswordRequired),
        Some(-17) => Err(Error::RateLimited(Some(std::time::Duration::from_secs(
            3600,
        )))),
        Some(-3 | -4 | -6 | -11 | -18) => Err(Error::RateLimited(Some(
            std::time::Duration::from_secs(300),
        ))),
        Some(..=-1) => Err(Error::Protocol),
        _ => Ok(result.clone()),
    }
}
