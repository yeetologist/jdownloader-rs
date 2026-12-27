use super::{
    Crawl, Entry, Error, HeaderValue, Method, Result, Url, Value, checked, decode, first, id, join,
    json, leaf, number, param, rows, rx, size,
};
use std::collections::{HashMap, HashSet};

pub(super) fn file(url: Url, v: &Value) -> Entry {
    Entry::new(url)
        .with_name(v["name"].as_str().map(str::to_owned))
        .with_size(number(&v["size"]))
}

fn values(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_object().into_iter().flat_map(serde_json::Map::values)
}

impl Crawl<'_> {
    pub(super) fn listing(&mut self, site: &str, u: &Url) -> Result<()> {
        let key = leaf(u)?;
        let mut api = match site {
            "blockfilestore.com" => join(
                u,
                &format!(
                    "https://www.blockfilestore.com/api/folder/get-public-folder?folderId={key}&originalFolderId={key}"
                ),
            )?,
            "download.ru" => join(u, &format!("https://download.ru/folders/{key}.json"))?,
            "copycase.com" | "uxlo.com" => return self.copycase(site, u),
            "nzbindex.com" => return self.nzb(u),
            _ => {
                let mut a = join(u, "https://api.datoid.cz/v1/getfilesoffolder")?;
                a.query_pairs_mut().append_pair("url", u.as_str());
                self.package = Some(key.to_owned());
                a
            }
        };
        self.web.set_last_url(Some(u.clone()));
        let v = json(&self.get(&api)?.body)?;
        if v["result"] == false || v["error"].is_string() {
            return Err(Error::NotFound);
        }
        if matches!(site, "datoid.cz" | "pornoid.cz") {
            for link in rows(&v["file_urls"])?.iter().take(self.options.max_items) {
                self.add(Entry::new(join(u, &id(link)?)?));
            }
            return Ok(());
        }
        let (folder, items, flag, dir, download) = if site == "download.ru" {
            (&v["object"], &v["contents"], "is_dir", "folders", "files")
        } else {
            (
                &v["result"]["detail"],
                &v["result"]["items"],
                "isFolder",
                "folder",
                "down",
            )
        };
        if site == "blockfilestore.com" && rows(items)?.is_empty() {
            return Err(Error::NotFound);
        }
        api.set_query(None);
        self.package = Some(id(&folder["name"])?);
        for item in rows(items)?.iter().take(self.options.max_items) {
            let is_dir = item[flag] == true;
            let prefix = if is_dir { dir } else { download };
            let url = join(&api, &format!("/{prefix}/{}", id(&item["id"])?))?;
            let e = if is_dir {
                Entry::new(url)
            } else {
                file(url, item)
            };
            self.add(e.with_subdir(self.package.clone()));
        }
        Ok(())
    }

    fn copycase(&mut self, site: &str, u: &Url) -> Result<()> {
        let path = u.path().strip_prefix("/folder/").ok_or(Error::InvalidUrl)?;
        let mut api = join(u, &format!("https://{site}/api/v1/file-folders/{path}"))?;
        for page in 1..=self.options.max_pages {
            api.set_query(None);
            if let Some(p) = &self.options.password {
                api.query_pairs_mut().append_pair("password", p);
            }
            if page > 1 {
                api.query_pairs_mut().append_pair("page", &page.to_string());
            }
            let p = self.web.page(Method::Get, &api)?;
            if p.status == 403 {
                return Err(Error::PasswordRequired);
            }
            let v = json(&checked(p)?.body)?;
            if page == 1 {
                let data = &v["data"];
                let mut names = Vec::new();
                if let Some(crumbs) = data["breadcrumbs"].as_array() {
                    for crumb in crumbs.iter().rev() {
                        names.push(id(&crumb["name"])?);
                    }
                }
                names.push(id(&data["name"])?);
                self.package = Some(names.join("/"));
            }
            let before = self.items.len();
            for (key, kind) in [("files", "file"), ("subfolders", "folder")] {
                for item in v[key].as_array().into_iter().flatten() {
                    if self.full() {
                        return Ok(());
                    }
                    let url = join(
                        &api,
                        &format!(
                            "/folder/{}/{kind}/{}",
                            id(&item["folder_share_key"])?,
                            id(&item["key"])?
                        ),
                    )?;
                    let e = if kind == "file" {
                        file(url, item)
                    } else {
                        Entry::new(url)
                    };
                    self.add(
                        e.with_subdir(self.package.clone())
                            .with_password(self.options.password.clone()),
                    );
                }
            }
            if self.full()
                || before == self.items.len()
                || number(&v["pagination"]["pages"]).is_none_or(|n| n <= page as u64)
            {
                break;
            }
        }
        Ok(())
    }

    fn nzb(&mut self, u: &Url) -> Result<()> {
        if let Some(path) = u.path().strip_prefix("/collection/") {
            self.add(Entry::new(join(
                u,
                &format!("https://nzbindex.com/download/{path}"),
            )?));
            return Ok(());
        }
        let mut api = join(u, "https://nzbindex.com/search/json")?;
        api.set_query(u.query());
        if param(u, "p").is_none() {
            api.query_pairs_mut().append_pair("p", "0");
        }
        api.query_pairs_mut().append_pair("p", "0");
        let v = json(&self.get(&api)?.body)?;
        for r in rows(&v["results"])? {
            if r["complete"] == false {
                continue;
            }
            let name = id(&r["name"])?;
            let clean = rx!(r"[^a-z0-9.\s-]").replace_all(&name, "");
            let clean = rx!("yenc").replace_all(&clean, "");
            let slug = rx!(r"\s").replace_all(clean.trim(), "-");
            self.add(Entry::new(join(
                &api,
                &format!("/download/{}/{slug}.nzb", id(&r["id"])?),
            )?));
            if self.full() {
                break;
            }
        }
        Ok(())
    }

    pub(super) fn freedisc(&mut self, u: &Url) -> Result<()> {
        let c = rx!(r"^/([^,]+),d-([0-9]+)")
            .captures(u.path())
            .ok_or(Error::InvalidUrl)?;
        let (_, [user, key]) = c.extract();
        let base = "https://freedisc.pl/directory/directory_data";
        let page = self
            .web
            .page(Method::Get, &join(u, &format!("{base}/get_tree/{user}"))?)?;
        if page.status == 404 {
            return Err(Error::Restricted);
        }
        let tree = json(&checked(page)?.body)?;
        let data = &tree["response"]["data"];
        let folders: HashMap<_, _> = values(data)
            .flat_map(values)
            .filter_map(|f| Some((id(&f["id"]).ok()?, f)))
            .collect();
        let mut names = Vec::new();
        let mut seen = HashSet::new();
        let mut current = key.to_owned();
        while seen.insert(current.clone()) {
            let node = folders.get(&current).ok_or(Error::NotFound)?;
            if current == key
                && number(&node["file_count"]) == Some(0)
                && number(&node["dir_count"]) == Some(0)
            {
                return Err(Error::Empty);
            }
            names.push(id(&node["name"])?);
            current = id(&node["parent_id"])?;
        }
        names.reverse();
        self.package = Some(names.join("/"));
        let files = json(
            &self
                .get(&join(u, &format!("{base}/get/{user}/{key}"))?)?
                .body,
        )?;
        for f in values(&data[key])
            .chain(values(&files["response"]["data"]["data"]))
            .take(self.options.max_items)
        {
            let kind = id(&f["type"])?;
            let slug = id(&f["name_url"])?;
            let mut e = Entry::new(join(
                u,
                &format!("https://freedisc.pl/{user},{kind}-{},{slug}", id(&f["id"])?),
            )?);
            if kind != "d" {
                let mut name = id(&f["name"])?;
                if let Some(ext) = first(
                    rx!(
                        r"-(mp[34]|avi|mkv|flac|wav|zip|rar|7z|pdf|jpe?g|png|gif|docx?|xlsx?|mov|webm|m4a|txt)$"
                    ),
                    &slug,
                ) && !name
                    .to_lowercase()
                    .ends_with(&format!(".{}", ext.to_lowercase()))
                {
                    name.push('.');
                    name.push_str(ext);
                }
                e = e
                    .with_name(Some(name))
                    .with_size(f["size_format"].as_str().and_then(|s| size(s, None)));
            }
            self.add(e.with_subdir(self.package.clone()));
        }
        Ok(())
    }

    pub(super) fn ctdisk(&mut self, u: &Url) -> Result<()> {
        let c = rx!(r"^/(dir|d)/(([0-9]+)-[0-9]+(?:-[a-f0-9]+)?)")
            .captures(u.path())
            .ok_or(Error::InvalidUrl)?;
        let (_, [path, d, user]) = c.extract();
        let mut api = join(u, "https://webapi.ctfile.com/getdir.php")?;
        api.query_pairs_mut()
            .append_pair("path", path)
            .append_pair("d", d)
            .append_pair("folder_id", param(u, "d").as_deref().unwrap_or("undefined"))
            .append_pair("fk", param(u, "fk").as_deref().unwrap_or_default())
            .append_pair("token", "0")
            .append_pair("ref", "")
            .append_pair("url", u.as_str())
            .append_pair(
                "passcode",
                self.options.password.as_deref().unwrap_or_default(),
            )
            .append_pair("r", &format!("0.{}", chrono::Utc::now().timestamp_millis()));
        let mut headers = crate::crawl::referer_headers(u);
        headers.insert(
            "x-requested-with",
            HeaderValue::from_static("XMLHttpRequest"),
        );
        headers.insert(
            "origin",
            HeaderValue::from_str(&u.origin().ascii_serialization())
                .map_err(|_| Error::InvalidUrl)?,
        );
        let v = json(&checked(self.web.page_with_headers(Method::Get, &api, &headers)?)?.body)?;
        match number(&v["code"]) {
            Some(401 | 423) => return Err(Error::PasswordRequired),
            Some(404 | 504) => return Err(Error::NotFound),
            Some(200) => (),
            _ => return Err(Error::Protocol),
        }
        self.package = Some(id(&v["file"]["folder_name"])?);
        let mut list = join(&api, &id(&v["file"]["url"])?)?;
        let count = param(&list, "iDisplayLength")
            .and_then(|n| n.parse().ok())
            .unwrap_or(100usize);
        let mut offset = param(&list, "iDisplayStart")
            .and_then(|n| n.parse().ok())
            .unwrap_or(0usize);
        let pairs: Vec<_> = list
            .query_pairs()
            .filter(|(k, _)| !matches!(k.as_ref(), "iDisplayStart" | "iDisplayLength"))
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        for _ in 0..self.options.max_pages {
            list.set_query(None);
            list.query_pairs_mut()
                .extend_pairs(&pairs)
                .append_pair("iDisplayLength", &count.to_string())
                .append_pair("iDisplayStart", &offset.to_string());
            let data =
                json(&checked(self.web.page_with_headers(Method::Get, &list, &headers)?)?.body)?;
            if number(&data["iTotalRecords"]) == Some(0) {
                break;
            }
            let items = rows(&data["aaData"])?;
            for item in items {
                self.ct_row(u, user, item)?;
                if self.full() {
                    return Ok(());
                }
            }
            offset = offset.saturating_add(items.len());
            if items.is_empty()
                || items.len() < count
                || number(&data["iTotalRecords"]).is_some_and(|n| n <= offset as u64)
            {
                break;
            }
        }
        Ok(())
    }

    fn ct_row(&mut self, u: &Url, user: &str, row: &Value) -> Result<()> {
        let check = id(&row[0])?;
        let html = id(&row[1])?;
        let name = first(rx!(r">([^<]+)</a>"), &html).map(decode);
        let e = if let Some(key) = first(rx!(r"load_subdir\(([0-9]+)"), &html)
            .or_else(|| first(rx!(r#"value="d([0-9]+)"#), &check))
        {
            let mut url = u.clone();
            url.set_query(Some(&format!("d={key}")));
            if let Some(hash) = first(rx!(r"load_subdir\([0-9]+,\s*'([a-f0-9]+)'"), &html) {
                url.query_pairs_mut().append_pair("fk", hash);
            }
            Entry::new(url)
                .with_password(self.options.password.clone())
                .with_subdir(Some(format!(
                    "{}/{}",
                    self.package.as_deref().unwrap_or_default(),
                    name.as_deref().unwrap_or(key)
                )))
        } else {
            let key = first(rx!(r#"value="f([0-9]+)"#), &check).ok_or(Error::Protocol)?;
            Entry::new(join(u, &format!("https://ctfile.com/fs/{user}-{key}"))?)
                .with_name(name)
                .with_size(size(&id(&row[2])?, None))
                .with_subdir(self.package.clone())
        };
        self.add(e);
        Ok(())
    }
}
