use super::{
    Crawler, Entry, Error, HashSet, HeaderMap, HeaderValue, Page, Pattern, Result, Url, Value,
    ajax, field, header, join, json, leaf, number, required, rows, rx, site_host, size, url,
    values,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use percent_encoding::percent_decode_str;

pub(super) fn b64(s: &str) -> Result<String> {
    String::from_utf8(STANDARD.decode(s).map_err(|_| Error::Protocol)?).map_err(|_| Error::Protocol)
}
impl Crawler<'_> {
    pub(super) fn odrive(&mut self, u: &Url) -> Result<()> {
        let id = u
            .path()
            .get(1..)
            .and_then(|s| s.split_once('/'))
            .ok_or(Error::InvalidUrl)?
            .1;
        let pw = self
            .options
            .password
            .clone()
            .or_else(|| {
                u.query_pairs()
                    .find(|(k, _)| k == "password")
                    .map(|(_, v)| v.into_owned())
            })
            .unwrap_or_default();
        let mut api = url("https://www.odrive.com/rest/weblink/list_folder")?;
        api.query_pairs_mut()
            .append_pair("weblinkUri", &format!("/{id}"))
            .append_pair("password", &pw);
        let data = self.data(&api)?;
        match number(&data["errorCode"]) {
            Some(202) => return Err(Error::NotFound),
            Some(404) => return Err(Error::PasswordRequired),
            Some(_) => return Err(Error::Protocol),
            None => {}
        }
        for item in data["data"]["items"].as_array().ok_or(Error::Protocol)? {
            let name = Some(field(&item["name"])?.to_owned());
            let e = if field(&item["fileType"])?.eq_ignore_ascii_case("folder") {
                let sub = url(&format!(
                    "https://odrive.com/folder{}",
                    field(&item["linkUri"])?
                ))?;
                if site_host(&sub) != Some("odrive.com") {
                    return Err(Error::Protocol);
                }
                Entry::new(sub).with_subdir(name)
            } else {
                Entry::new(url(item["downloadUrl"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or(Error::Unsupported)?)?)
                .with_name(name)
                .with_size(number(&item["size"]).filter(|n| *n > 0))
            };
            self.push(e.with_password(Some(pw.clone())));
            if self.full() {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn open_drive(&mut self, u: &Url) -> Result<()> {
        let id = if self.site == "od.lk" {
            leaf(u)
        } else {
            u.query().ok_or(Error::InvalidUrl)?
        };
        let p = self.get(&url(&format!("https://od.lk/fl/{id}"))?)?;
        let token = required(rx!(r#"data-csrftoken=["']([^"']+)"#), &p.body)?;
        let mut headers = ajax(&p.url);
        headers.insert(header::ORIGIN, HeaderValue::from_static("https://od.lk"));
        headers.insert(
            "x-ajax-csrf-token",
            HeaderValue::from_str(token).map_err(|_| Error::Protocol)?,
        );
        let mut last = "0".to_owned();
        let mut ids = HashSet::new();
        for page in 0..self.options.max_pages {
            let offset = ids.len();
            let body = url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs([
                    ("action", "files.load-folder-content"),
                    ("folder_id", id),
                    ("with_breadcrumbs", "1"),
                    ("last_request_time", &last),
                    ("public", "1"),
                    ("offset", &offset.to_string()),
                    ("order_by", "name"),
                    ("order_type", "asc"),
                    ("search_query", ""),
                ])
                .finish();
            let root = json(
                &self
                    .request(&url("https://od.lk/ajax")?, &headers, Some(body), false)?
                    .body,
            )?;
            if !root["error"]["code"].is_null() {
                return Err(Error::NotFound);
            }
            if page == 0 {
                let name = root["Name"].as_str().unwrap_or(id);
                self.title = Some(
                    if let Some(encoded) = u.query().and_then(|q| q.strip_prefix("folderpath=")) {
                        format!(
                            "{}/{name}",
                            b64(&percent_decode_str(encoded).decode_utf8_lossy())?
                        )
                    } else {
                        name.to_owned()
                    },
                );
            }
            self.drive_items(&root, &mut ids)?;
            if self.full() || ids.len() - offset < 100 {
                break;
            }
            last = root["DirUpdateTime"]
                .as_str()
                .map_or_else(|| root["DirUpdateTime"].to_string(), str::to_owned);
        }
        Ok(())
    }
    fn drive_items(&mut self, root: &Value, ids: &mut HashSet<String>) -> Result<()> {
        for (kind, key) in [("Files", "FileId"), ("Folders", "FolderID")] {
            for item in rows(&root[kind]) {
                if self.full() {
                    return Ok(());
                }
                if item[key].is_null() {
                    return Err(Error::Protocol);
                }
                if !ids.insert(item[key].to_string()) {
                    continue;
                }
                let mut link = url(field(&item["Link"])?)?;
                if kind == "Files" {
                    let bytes =
                        number(&item["Size"]).or_else(|| size(item["Size"].as_str()?, Some(true)));
                    self.push(
                        Entry::new(link)
                            .with_name(Some(field(&item["Name"])?.to_owned()))
                            .with_size(bytes),
                    );
                } else {
                    if !matches!(site_host(&link), Some("od.lk" | "opendrive.com")) {
                        return Err(Error::Protocol);
                    }
                    link.set_query(Some(&format!(
                        "folderpath={}",
                        STANDARD.encode(self.title.as_deref().unwrap_or_default())
                    )));
                    self.push(Entry::new(link));
                }
            }
        }
        Ok(())
    }
    pub(super) fn attachment(&mut self, u: &Url, h: &HeaderMap) -> bool {
        let name = jd_form::disposition::filename(
            h.get(header::CONTENT_DISPOSITION)
                .and_then(|v| v.to_str().ok()),
        );
        if name.is_none()
            && !h
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| {
                    rx!(r"^(?:application/(?:octet-stream|pdf|zip)|audio/|video/|image/)")
                        .is_match(v)
                })
        {
            return false;
        }
        let bytes = h
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()?.parse().ok());
        self.push(Entry::new(u.clone()).with_name(name).with_size(bytes));
        true
    }
    pub(super) fn orange(&mut self, u: &Url) -> Result<()> {
        let mut probe = u.clone();
        probe.set_query(Some("dl=1"));
        match self.request(&probe, &HeaderMap::new(), None, true) {
            Ok(Page {
                location: Some(dest),
                ..
            }) => {
                if !dest
                    .host_str()
                    .is_some_and(|s| matches!(s, "drive.google.com" | "docs.google.com"))
                {
                    return Err(Error::Unsupported);
                }
                self.push(Entry::new(dest));
                return Ok(());
            }
            Ok(_) if !self.items.is_empty() => return Ok(()),
            Ok(_) | Err(Error::NotFound) => {}
            Err(e) => return Err(e),
        }
        let p = self.get(u)?;
        let path = p.url.path().trim_end_matches('/');
        self.title = Some(path.to_owned());
        let re = Pattern::new(&format!(r#"({}/[^/?#"]+)""#, regex::escape(path)));
        for raw in values(&re, &p.body) {
            self.push(Entry::new(join(&p.url, raw)?));
        }
        if self.items.is_empty() {
            return Err(Error::NotFound);
        }
        Ok(())
    }
}
