use super::{
    Api, Crawl, Entry, Error, HeaderValue, Method, Result, Session, Url, Value, ajax, checked,
    first, id, join, json, number, param, rows, rx, unescape,
};

fn cookie(web: &Session<'_, dyn Api + '_>, u: &Url) -> Option<String> {
    let header = web.cookies().header_for(u)?;
    header
        .to_str()
        .ok()?
        .split("; ")
        .find_map(|s| s.strip_prefix("BDCLND=").map(str::to_owned))
}

impl Crawl<'_> {
    pub(super) fn baidu(&mut self, u: &Url) -> Result<()> {
        if !u.path().starts_with("/share/init") {
            self.web.page(Method::Get, &join(u, "/")?)?;
        }
        let mut page = self.get(u)?;
        if page.url.path() == "/share/home" {
            return self.feed(u);
        }
        let mut key = param(&page.url, "surl")
            .or_else(|| {
                first(rx!(r"(?:/s/|/e/|surl=)([a-z0-9_-]+)"), page.url.as_str()).map(str::to_owned)
            })
            .unwrap_or_default();
        let password = self
            .options
            .password
            .clone()
            .or_else(|| param(u, "linkpassword"));
        if matches!(page.url.path(), "/share/init" | "/e/verify") {
            self.verify(
                &page.url,
                &key,
                password.as_deref().ok_or(Error::PasswordRequired)?,
            )?;
            if !key.starts_with('1') {
                key.insert(0, '1');
            }
            page = self.get(&join(u, &format!("/s/{key}"))?)?;
        }
        if page.url.path().contains("/error")
            || rx!(r"share_nofound_des|error-reason").is_match(&page.body)
        {
            return Err(Error::NotFound);
        }
        let dir = first(rx!(r"(?:dir/path=|list/path=|&dir=)([^&?]+)"), u.as_str()).map(unescape);
        let raw = first(
            rx!(r"(?:setData|locals\.mset)\((\{.*?\})\)\s*;"),
            &page.body,
        )
        .or_else(|| first(rx!(r"window\.yunData\s*=\s*(\{.*?\});"), &page.body));
        let root = raw.map(json).transpose()?.unwrap_or_default();
        let info = root.get("saasShareInfo").unwrap_or(&root);
        let uk = id(&info["share_uk"])
            .or_else(|_| id(&info["uk"]))
            .ok()
            .or_else(|| param(u, "uk"));
        let share = id(&info["shareid"]).ok().or_else(|| param(u, "shareid"));
        let embedded = info["file_list"]
            .get("list")
            .unwrap_or_else(|| &info["file_list"]);
        for n in 1..=self.options.max_pages {
            let data;
            let list = if n == 1 && dir.is_none() && embedded.is_array() {
                embedded
            } else {
                let mut api = join(
                    u,
                    "/share/list?is_from_web=true&order=other&desc=1&showempty=0&web=1&num=100&channel=chunlei&app_id=250528&bdstoken=&clienttype=0",
                )?;
                if let Some(token) = cookie(&self.web, u) {
                    api.query_pairs_mut()
                        .append_pair("sekey", &unescape(&token));
                }
                api.query_pairs_mut()
                    .append_pair("uk", uk.as_deref().ok_or(Error::Protocol)?)
                    .append_pair("shareid", share.as_deref().ok_or(Error::Protocol)?)
                    .append_pair("dir", dir.as_deref().unwrap_or("/"))
                    .append_pair("page", &n.to_string())
                    .append_pair("t", &format!("0.{}", chrono::Utc::now().timestamp_millis()));
                data =
                    json(&checked(self.web.page_with_headers(Method::Get, &api, &ajax())?)?.body)?;
                match data["errno"].as_i64() {
                    Some(2) => return Err(Error::Empty),
                    Some(-9) => return Err(Error::PasswordRequired),
                    Some(-62) => return Err(Error::CaptchaRequired),
                    None | Some(0) => (),
                    _ => return Err(Error::NotFound),
                }
                &data["list"]
            };
            let files = rows(list)?;
            self.baidu_files(u, &key, share.as_deref(), files, password.as_deref())?;
            if self.full() || files.len() < 100 {
                break;
            }
        }
        Ok(())
    }

    fn verify(&mut self, u: &Url, key: &str, password: &str) -> Result<()> {
        let mut api = join(
            u,
            "/share/verify?channel=chunlei&web=1&app_id=250528&bdstoken=&clienttype=0",
        )?;
        api.query_pairs_mut()
            .append_pair("surl", key)
            .append_pair("t", &chrono::Utc::now().timestamp_millis().to_string());
        let mut referer = api.clone();
        referer.set_path("/share/init");
        let mut headers = ajax();
        headers.insert(
            "referer",
            HeaderValue::from_str(referer.as_str()).map_err(|_| Error::InvalidUrl)?,
        );
        let body = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("pwd", password)
            .append_pair("vcode", "")
            .append_pair("vcode_str", "")
            .finish();
        let v = json(
            &checked(
                self.web
                    .page_with_headers(Method::Post(body), &api, &headers)?,
            )?
            .body,
        )?;
        match v["errno"].as_i64() {
            Some(-62) => Err(Error::CaptchaRequired),
            None | Some(0) if cookie(&self.web, u).is_some() => Ok(()),
            _ => Err(Error::PasswordRequired),
        }
    }

    fn baidu_files(
        &mut self,
        u: &Url,
        key: &str,
        share: Option<&str>,
        files: &[Value],
        password: Option<&str>,
    ) -> Result<()> {
        for f in files {
            let Some(name) = f["server_filename"].as_str().filter(|n| !n.is_empty()) else {
                continue;
            };
            if number(&f["isdelete"]) == Some(1) {
                continue;
            }
            let path = f["path"].as_str().unwrap_or_default();
            let parent = path.strip_suffix(name).unwrap_or(path);
            let pretty = rx!("^/sharelink[0-9]+-[0-9]+/").replace_all(parent, "");
            let dir = crate::crawl::sanitize_subdir(&pretty);
            let mut target = if key.is_empty() {
                u.clone()
            } else {
                join(u, &format!("/s/{key}"))?
            };
            let e = if number(&f["isdir"]) == Some(1) {
                if path.is_empty() {
                    continue;
                }
                let encoded = url::form_urlencoded::byte_serialize(path.as_bytes())
                    .collect::<String>()
                    .replace('+', "%20");
                target.set_fragment(Some(&format!("list/path={encoded}")));
                Entry::new(target)
            } else {
                if let Some(link) = f["dlink"].as_str().filter(|s| !s.is_empty()) {
                    target = join(u, link)?;
                } else {
                    target.set_fragment(Some(&format!("file/{}", id(&f["fs_id"])?)));
                }
                let visible = match share {
                    Some(share) if rx!(r"^\.[a-z0-9]+$").is_match(name) => {
                        if key.is_empty() {
                            format!("{share}{name}")
                        } else {
                            format!("{key}_{share}{name}")
                        }
                    }
                    _ => name.to_owned(),
                };
                Entry::new(target)
                    .with_name(Some(visible))
                    .with_size(number(&f["size"]))
            };
            if self.package.is_none() {
                self.package.clone_from(&dir);
            }
            self.add(
                e.with_package(dir.clone())
                    .with_subdir(dir)
                    .with_password(password.map(str::to_owned)),
            );
            if self.full() {
                break;
            }
        }
        Ok(())
    }

    fn feed(&mut self, u: &Url) -> Result<()> {
        let uk = param(u, "uk").ok_or(Error::InvalidUrl)?;
        let mut start = 0;
        for _ in 0..self.options.max_pages {
            let mut api = join(
                u,
                "/pcloud/feed/getsharelist?category=0&auth_type=1&request_location=share_home&limit=60&channel=chunlei&clienttype=0&web=1&logid=&bdstoken=null",
            )?;
            api.query_pairs_mut()
                .append_pair("query_uk", &uk)
                .append_pair("start", &start.to_string())
                .append_pair("t", &chrono::Utc::now().timestamp_millis().to_string());
            let v = json(&checked(self.web.page_with_headers(Method::Get, &api, &ajax())?)?.body)?;
            let before = start;
            for record in v["records"].as_array().ok_or(Error::NotFound)? {
                if let Some(files) = record["filelist"].as_array() {
                    self.baidu_files(
                        u,
                        &id(&record["shorturl"])?,
                        id(&record["shareid"]).ok().as_deref(),
                        files,
                        None,
                    )?;
                    start += files.len();
                    if self.full() {
                        return Ok(());
                    }
                }
            }
            if start - before < 60 {
                break;
            }
        }
        Ok(())
    }
}
