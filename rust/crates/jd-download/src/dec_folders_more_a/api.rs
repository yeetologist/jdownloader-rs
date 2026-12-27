use super::{
    Entry, Error, Folder, HashSet, HeaderMap, HeaderValue, Method, ResultOf, Url, Value, Web,
    checked, field, file, first, get, header, id, join, json, leaf, list, number, on_domain,
    required, rx, selected, size, url,
};
use base64::{Engine, engine::general_purpose::STANDARD};

fn fetch(w: &mut Web<'_>, u: &Url) -> ResultOf<Value> {
    let mut h = HeaderMap::new();
    h.insert(
        header::ACCEPT,
        HeaderValue::from_static("application/json, text/plain, */*"),
    );
    if u.host_str() == Some("cloud.saikoanimes.net") {
        h.insert(
            "x-requested-with",
            HeaderValue::from_static("XMLHttpRequest"),
        );
    }
    if u.host_str() == Some("filer.net") {
        h.insert(header::USER_AGENT, HeaderValue::from_static("JDownloader"));
    }
    json(&checked(w.page_with_headers(Method::Get, u, &h)?)?.body)
}
impl Folder<'_> {
    pub(super) fn cloud(&mut self, w: &mut Web<'_>) -> ResultOf {
        let base = self.url.clone();
        let key = base.path().split('/').nth(2).ok_or(Error::InvalidUrl)?;
        let hash = leaf(&base);
        fetch(w, &join(&base, &format!("/api/sharing/{key}"))?)?;
        let mut next = join(
            &base,
            &format!("/api/sharing/folders/{hash}/{key}?sort=created_at&direction=DESC&page=1"),
        )?;
        let mut pages = HashSet::new();
        for _ in 0..self.options.max_pages {
            if !pages.insert(next.clone()) {
                break;
            }
            let data = fetch(w, &next)?;
            self.package.get_or_insert_with(|| {
                field(&data["meta"]["root"]["data"]["attributes"], "name")
                    .unwrap_or(key)
                    .to_owned()
            });
            for row in list(&data["data"])? {
                let item = &row["data"];
                let attr = &item["attributes"];
                let name = required(attr, "name")?;
                if item["type"] == "folder" {
                    self.child(
                        join(&base, &format!("/share/{key}/files/{}", id(&item["id"])?))?,
                        name,
                    );
                } else {
                    self.add(
                        file(
                            url(required(attr, "file_url")?)?,
                            Some(name),
                            number(&attr["filesize"])
                                .or_else(|| size(field(attr, "filesize")?, None)),
                        )
                        .with_subdir(self.package.clone()),
                    );
                }
                if self.full() {
                    return Ok(());
                }
            }
            let Some(path) = field(&data["links"], "next") else {
                break;
            };
            next = join(&next, path)?;
        }
        Ok(())
    }
    pub(super) fn drive(&mut self, w: &mut Web<'_>) -> ResultOf {
        let base = url(&format!("https://{}", self.site))?;
        let key = leaf(&self.url).to_owned();
        for page in 1..=self.options.max_pages {
            let data = fetch(
                w,
                &join(
                    &base,
                    &format!(
                        "/api/v1/shareable-links/{key}?withEntries=true&page={page}&order=updated_at:desc"
                    ),
                )?,
            )?;
            let children = &data["folderChildren"];
            if children.is_null() {
                return Err(Error::NotFound);
            }
            let root = &data["link"]["entry"];
            self.package = Some(field(root, "name").unwrap_or(&key).to_owned());
            let rows = if number(&children["total"]) == Some(0) {
                std::slice::from_ref(root)
            } else {
                list(&children["data"])?
            };
            for item in rows {
                let name = required(item, "name")?;
                if item["type"] == "folder" {
                    let parent = key.split_once(':').map_or(key.as_str(), |v| v.0);
                    self.child(
                        join(
                            &base,
                            &format!("/drive/s/{parent}:{}", required(item, "hash")?),
                        )?,
                        name,
                    );
                } else {
                    let mut u = join(&base, required(item, "url")?)?;
                    u.query_pairs_mut()
                        .append_pair("shareable_link", &id(&data["link"]["id"])?)
                        .append_pair("password", "null")
                        .append_pair("thumbnail", "");
                    self.add(file(u, Some(name), number(&item["file_size"])));
                }
                if self.full() {
                    return Ok(());
                }
            }
            if number(&children["last_page"]).is_none_or(|last| page as u64 >= last) {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn fshare(&mut self, w: &mut Web<'_>) -> ResultOf {
        let base = url("https://www.fshare.vn")?;
        let mut next = join(
            &base,
            &format!(
                "/api/v3/files/folder?linkcode={}&sort=type,name",
                leaf(&self.url)
            ),
        )?;
        let mut seen = HashSet::new();
        for _ in 0..self.options.max_pages {
            if !seen.insert(next.clone()) {
                break;
            }
            let data = fetch(w, &next)?;
            self.package.get_or_insert_with(|| {
                field(&data["current"], "name")
                    .unwrap_or_else(|| leaf(&self.url))
                    .to_owned()
            });
            for item in list(&data["items"])? {
                let Some(key) = field(item, "linkcode") else {
                    continue;
                };
                let name = field(item, "name");
                let bytes = number(&item["size"]).filter(|n| *n > 0);
                let folder = item["mimetype"].is_null() && bytes.is_none();
                let kind = if folder { "folder" } else { "file" };
                let u = join(&base, &format!("/{kind}/{key}"))?;
                let path = field(item, "path").or(if folder { name } else { None });
                self.add(
                    file(u, if folder { None } else { name }, bytes)
                        .with_subdir(path.map(str::to_owned)),
                );
                if self.full() {
                    return Ok(());
                }
            }
            let Some(path) = field(&data["_links"], "next") else {
                break;
            };
            next = join(&base, &format!("/api{path}"))?;
        }
        Ok(())
    }
    pub(super) fn filer(&mut self, w: &mut Web<'_>) -> ResultOf {
        let mut u = url(&format!("https://filer.net/api/folder/{}", leaf(&self.url)))?;
        let mut data = fetch(w, &u)?;
        if number(&data["code"]) == Some(201) {
            u.query_pairs_mut()
                .append_pair("password", self.password()?);
            data = fetch(w, &u)?;
        }
        match number(&data["code"]) {
            Some(506) => return Err(Error::NotFound),
            Some(201) => return Err(Error::PasswordRequired),
            _ => {}
        }
        self.package = field(&data, "name").map(str::to_owned);
        for item in list(&data["files"])?.iter().take(self.options.max_items) {
            self.add(file(
                join(&u, &format!("/get/{}", required(item, "hash")?))?,
                field(item, "name"),
                number(&item["size"]),
            ));
        }
        Ok(())
    }
    pub(super) fn free(&mut self, w: &mut Web<'_>) -> ResultOf {
        let key = leaf(&self.url).to_owned();
        if key.bytes().all(|b| b.is_ascii_lowercase()) {
            return Err(Error::NotFound);
        }
        let base = url("https://api.scw.iliad.fr/freetransfert/v2/")?;
        let data = fetch(w, &join(&base, &format!("transfers/{key}"))?)?;
        let rows = list(&data["files"])?;
        if rows.len() > 1 {
            self.package = Some(key.clone());
        }
        for item in rows.iter().take(self.options.max_items) {
            let path = required(item, "path")?;
            let mut u = join(&base, "files")?;
            u.query_pairs_mut()
                .append_pair("transferKey", &key)
                .append_pair("path", path);
            let value = fetch(w, &u)?;
            let (dir, name) = path
                .rsplit_once('/')
                .map_or((None, path), |(d, n)| (Some(d.to_owned()), n));
            self.add(
                file(
                    url(required(&value, "url")?)?,
                    Some(name),
                    number(&item["size"]),
                )
                .with_subdir(dir),
            );
        }
        Ok(())
    }
    pub(super) fn live(&mut self, w: &mut Web<'_>) -> ResultOf {
        let landing = get(w, &self.url)?;
        let path = landing.url.path();
        let user = first(rx!(r"/portal/public-shares/([^/]+)"), path).ok_or(Error::NotFound)?;
        self.package = Some(user.to_owned());
        let mut part = "files".to_owned();
        if let Some((_, encoded)) = path.split_once("/*_") {
            let bytes = STANDARD
                .decode(percent_encoding::percent_decode_str(encoded).collect::<Vec<_>>())
                .map_err(|_| Error::Protocol)?;
            let dir = String::from_utf8(bytes).map_err(|_| Error::Protocol)?;
            part = format!("directory/{dir}/files");
        }
        for page in 1..=self.options.max_pages {
            let u = url(&format!(
                "https://public.livedrive.com/portal/account/sharing/withme/{user}/{part}?count=50&page={page}&includePublicShares=true&includePrivateShares=false"
            ))?;
            let data = fetch(w, &u)?;
            for item in list(&data["resourceList"])? {
                let code = STANDARD.encode(id(&item["fileId"])?);
                let name = required(item, "name")?;
                let kind = match number(&item["type"]) {
                    Some(1) => "file/",
                    Some(2) => "",
                    _ => continue,
                };
                let target = join(&u, &format!("/portal/public-shares/{user}/{kind}*_{code}"))?;
                if kind.is_empty() {
                    self.child(target, name);
                } else {
                    self.add(
                        file(selected(target, "1"), Some(name), number(&item["size"]))
                            .with_subdir(self.package.clone()),
                    );
                }
                if self.full() {
                    return Ok(());
                }
            }
            if number(&data["pageCount"]).is_none_or(|n| n <= page as u64) {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn koofr(&mut self, w: &mut Web<'_>) -> ResultOf {
        let landing = get(w, &self.url)?;
        let key = first(rx!(r"/links/([a-f0-9-]+)"), landing.url.path()).ok_or(Error::NotFound)?;
        let path = landing
            .url
            .query_pairs()
            .find(|p| p.0 == "path")
            .map_or_else(|| "/".to_owned(), |p| p.1.into_owned());
        let host = if landing
            .url
            .host_str()
            .is_some_and(|h| on_domain(h, "koofr.eu"))
        {
            "koofr.eu"
        } else {
            "koofr.net"
        };
        let mut u = url(&format!("https://app.{host}/api/v2/public/links/{key}"))?;
        u.query_pairs_mut().append_pair(
            "password",
            self.options.password.as_deref().unwrap_or_default(),
        );
        let data = fetch(w, &u).map_err(password_error)?;
        if data["isOnline"] != true {
            return Err(Error::NotFound);
        }
        let root = required(&data, "name")?;
        self.package = Some(if path != "/" && !path.contains(&format!("/{root}")) {
            format!("{root}{path}")
        } else {
            root.to_owned()
        });
        u.set_path(&format!("{}/bundle", u.path()));
        u.query_pairs_mut().append_pair("path", &path);
        let data = fetch(w, &u).map_err(password_error)?;
        for item in list(&data["files"])?.iter().take(self.options.max_items) {
            let name = required(item, "name")?;
            let sub = format!("{}/{name}", path.trim_end_matches('/'));
            let mut target = url(&format!("https://app.koofr.net/links/{key}"))?;
            target.query_pairs_mut().append_pair("path", &sub);
            let entry = if item["type"] == "dir" {
                Entry::new(target).with_subdir(self.package.as_ref().map(|p| format!("{p}/{name}")))
            } else {
                file(selected(target, "1"), Some(name), number(&item["size"]))
                    .with_subdir(self.package.clone())
            };
            self.add(entry.with_password(self.options.password.clone()));
        }
        Ok(())
    }
}
fn password_error(e: Error) -> Error {
    if e == Error::AccountRequired {
        Error::PasswordRequired
    } else {
        e
    }
}
