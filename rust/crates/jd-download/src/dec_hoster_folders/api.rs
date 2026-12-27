use super::{
    Entry, Error, Folder, HeaderMap, HeaderValue, Method, Page, Web, checked, decode, endpoint,
    field, files, first, form, get, header, json, json_body, json_post, number, parse_http_url,
    required, rx, selected, size, string,
};

fn nitro_endpoint(web: &mut Web<'_>) -> Result<url::Url, Error> {
    for domain in super::ALL_DOMAINS
        .iter()
        .filter(|d| super::primary(d) == Some("nitroflare.com"))
    {
        let root = endpoint(&format!("https://{domain}/"))?;
        match get(web, &root) {
            Ok(page) if page.body.to_ascii_lowercase().contains(domain) => {
                return page
                    .url
                    .join("/ajax/folder.php")
                    .map_err(|_| Error::Protocol);
            }
            Err(e @ (Error::Cancelled | Error::RateLimited(_))) => return Err(e),
            _ => {}
        }
    }
    Err(Error::Protocol)
}

fn password_page(p: Page) -> Result<Page, Error> {
    if matches!(p.status, 401 | 403) {
        return Err(Error::PasswordRequired);
    }
    checked(p)
}

impl Folder<'_> {
    pub(super) fn api(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        match self.site {
            "sendgb.com" => self.sendgb(web),
            "anon.services" => self.anon(web),
            "dropmb.com" => self.dropmb(web),
            "wesendit.com" => self.wesendit(web),
            "webshare.cz" => self.webshare(web),
            _ => self.nitro(web),
        }
    }

    fn sendgb(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        let id = self.id().to_owned();
        web.seed_domain("sendgb.com", "l_code_3", "en");
        let base = format!("https://api.sendgb.com/api/download/{id}");
        let mut data = json_body(&get(web, &endpoint(&base)?)?.body)?;
        if data["ok"] != true {
            return Err(Error::NotFound);
        }
        let mut password = None;
        if data["is_protected"] == true && data["is_unlocked"] != true {
            let pw = self
                .options
                .password
                .as_ref()
                .ok_or(Error::PasswordRequired)?;
            let verify = json_post(
                web,
                &endpoint(&format!("{base}/verify-password"))?,
                &json!({"password":pw}),
                HeaderMap::new(),
            )?;
            if json_body(&password_page(verify)?.body)?["ok"] != true {
                return Err(Error::PasswordRequired);
            }
            let mut url = endpoint(&base)?;
            url.query_pairs_mut().append_pair("password", pw);
            data = json_body(&password_page(web.page(Method::Get, &url)?)?.body)?;
            if data["ok"] != true {
                return Err(Error::NotFound);
            }
            password = Some(pw.clone());
        }
        self.package = Some(field(&data, "transfer_name").unwrap_or(&id).to_owned());
        let content = endpoint(&format!("https://www.sendgb.com/download/{id}"))?;
        if files(&data)?.is_empty() {
            return Err(Error::NotFound);
        }
        for (i, f) in files(&data)?.iter().enumerate() {
            let key = string(&f["selection_id"]).unwrap_or_else(|_| i.to_string());
            self.add(
                Entry::new(selected(&content, &key))
                    .with_name(field(f, "name").map(str::to_owned))
                    .with_size(number(&f["size"]))
                    .with_password(password.clone()),
            );
        }
        Ok(())
    }

    fn dropmb(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        let base = format!("https://dropmb.com/api/shares/{}", self.id());
        let body = self
            .options
            .password
            .as_ref()
            .map_or_else(|| json!({}), |pw| json!({"password":pw}));
        password_page(json_post(
            web,
            &endpoint(&format!("{base}/token"))?,
            &body,
            HeaderMap::new(),
        )?)?;
        let data = json_body(&password_page(web.page(Method::Get, &endpoint(&base)?)?)?.body)?;
        self.package = field(&data, "name").map(str::to_owned);
        if files(&data)?.is_empty() {
            return Err(Error::NotFound);
        }
        for f in files(&data)? {
            let id = string(&f["id"])?;
            let url = endpoint(&format!("{base}/files/{id}"))?;
            self.add(
                Entry::new(url)
                    .with_name(Some(required(f, "name")?.to_owned()))
                    .with_size(number(&f["size"]))
                    .with_password(self.options.password.clone()),
            );
        }
        Ok(())
    }

    fn anon(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        let id = first(rx!(r"^/folder/([a-f0-9-]+)"), self.url.path())
            .ok_or(Error::InvalidUrl)?
            .to_ascii_lowercase();
        if id.replace('-', "").len() != 32 {
            return Err(Error::NotFound);
        }
        let password = self
            .url
            .query_pairs()
            .find(|(k, _)| k == "folder_pw")
            .map(|(_, v)| v.into_owned())
            .or_else(|| self.options.password.clone());
        let mut url = endpoint(&format!("https://anon.services/api/folders/{id}"))?;
        if let Some(pw) = &password {
            url.query_pairs_mut().append_pair("folder_pw", pw);
        }
        let data = json_body(&password_page(web.page(Method::Get, &url)?)?.body)?;
        if data["banned"] == true {
            return Err(Error::NotFound);
        }
        self.package = Some(required(&data, "folder_name")?.to_owned());
        for (list, kind) in [("files", "file"), ("subfolders", "folder")] {
            for f in data[list].as_array().into_iter().flatten() {
                let uuid = required(f, &format!("{kind}_uuid"))?;
                if !rx!(r"^[a-f0-9-]{32,}$").is_match(uuid) {
                    return Err(Error::Protocol);
                }
                let mut child = endpoint(&format!("https://anon.services/{kind}/{uuid}"))?;
                if let Some(pw) = &password {
                    child
                        .query_pairs_mut()
                        .append_pair(&format!("{kind}_pw"), pw);
                }
                self.add(
                    Entry::new(child)
                        .with_subdir(self.package.clone())
                        .with_name(field(f, "filename").map(str::to_owned))
                        .with_size(number(&f["size"]))
                        .with_password(password.clone()),
                );
            }
        }
        Ok(())
    }

    fn wesendit(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        let id = first(rx!(r"^/(?:dl/)?([a-z0-9]+)"), self.url.path()).ok_or(Error::InvalidUrl)?;
        if id == id.to_ascii_lowercase() {
            return Err(Error::NotFound);
        }
        let mut headers = HeaderMap::new();
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://www.wesendit.com"),
        );
        headers.insert(
            header::REFERER,
            HeaderValue::from_static("https://www.wesendit.com/"),
        );
        headers.insert(
            header::ACCEPT,
            HeaderValue::from_static("application/json, text/plain, */*"),
        );
        let url =
            endpoint("https://api-prod.wesendit.com/web2/api/files/transfers/public/details")?;
        let data =
            json_body(&checked(json_post(web, &url, &json!({"publicId":id}), headers)?)?.body)?;
        self.package = Some(required(&data, "name")?.to_owned());
        for f in files(&data)? {
            self.add(
                Entry::new(selected(&self.url, &string(&f["id"])?))
                    .with_name(Some(required(f, "name")?.to_owned()))
                    .with_size(number(&f["size"])),
            );
        }
        Ok(())
    }

    fn nitro(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        let user = self.url.path().split('/').nth(2).ok_or(Error::InvalidUrl)?;
        let base = format!("userId={user}&{}&perPage=100", form("folder", self.id()));
        let url = nitro_endpoint(web)?;
        for page in 1..=self.options.max_pages {
            let before = self.items.len();
            let post = Method::Post(format!("{base}&page={page}"));
            let data = json_body(&checked(web.page(post, &url)?)?.body)?;
            let total = number(&data["total"]).ok_or(Error::Protocol)?;
            if total == 0 {
                return Err(Error::NotFound);
            }
            self.package = Some(field(&data, "name").unwrap_or_else(|| self.id()).to_owned());
            for f in files(&data)? {
                let raw = required(f, "url")?;
                let child = parse_http_url(raw, Some(&url.join("/").map_err(|_| Error::Protocol)?))
                    .ok_or(Error::Protocol)?;
                let bytes = number(&f["size"]).or_else(|| size(field(f, "size")?, None));
                self.add(
                    Entry::new(child)
                        .with_name(Some(required(f, "name")?.to_owned()))
                        .with_size(bytes),
                );
            }
            if self.full()
                || before == self.items.len()
                || files(&data)?.len() < 100
                || self.items.len() as u64 >= total
            {
                break;
            }
        }
        Ok(())
    }

    fn webshare(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        let url = endpoint("https://webshare.cz/api/folder/")?;
        for _ in 0..self.options.max_pages {
            let before = self.items.len();
            web.check()?;
            let post = format!("ident={}&offset={before}&limit=100&wst=", self.id());
            let mut headers = HeaderMap::new();
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/x-www-form-urlencoded"),
            );
            let response = web
                .api
                .post(&url, &headers, post, None)
                .map_err(|_| Error::Network)?;
            if let Some(secs) = crate::retry::response_delay(&response) {
                return Err(Error::RateLimited(Some(std::time::Duration::from_secs(
                    secs,
                ))));
            }
            match response.status().as_u16() {
                200 => {}
                404 | 410 => return Err(Error::NotFound),
                429 | 503 => return Err(Error::RateLimited(None)),
                401 | 403 => return Err(Error::Restricted),
                _ => return Err(Error::Protocol),
            }
            let body = crate::hostweb::read_text(response)?;
            if rx!(r"<message>\s*Folder not found").is_match(&body) {
                return Err(Error::NotFound);
            }
            if before == 0 {
                self.package = first(rx!(r"<name>([^<]+)</name>"), &body).map(decode);
            }
            for m in rx!(r"<file>(.*?)</file>").captures_iter(&body) {
                let row = &m[1];
                let id = first(rx!(r"<ident>([a-z0-9]+)</ident>"), row).ok_or(Error::Protocol)?;
                let child = endpoint(&format!("https://webshare.cz/#/file/{id}"))?;
                self.add(
                    Entry::new(child)
                        .with_name(first(rx!(r"<name>([^<]+)</name>"), row).map(decode))
                        .with_size(
                            first(rx!(r"<size>(\d+)</size>"), row).and_then(|s| s.parse().ok()),
                        ),
                );
            }
            if self.full() || self.items.len() - before < 100 {
                break;
            }
        }
        Ok(())
    }
}
