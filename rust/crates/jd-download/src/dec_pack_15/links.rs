use super::{
    Crawler, Entry, Error, HeaderMap, HeaderValue, Page, Result, Url, extract_href_urls,
    extract_plaintext_urls, family, field, header, join, json, leaf, referer_headers, required, rx,
    site_host, url,
};

pub(super) fn ajax(u: &Url) -> HeaderMap {
    let mut headers = referer_headers(u);
    headers.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    headers.insert(
        header::ACCEPT,
        HeaderValue::from_static("application/json, text/javascript, */*; q=0.01"),
    );
    headers
}
pub(super) fn form(u: &Url) -> HeaderMap {
    let mut headers = ajax(u);
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/x-www-form-urlencoded; charset=UTF-8"),
    );
    headers
}

impl Crawler<'_> {
    pub(super) fn short(&mut self, u: &Url) -> Result<()> {
        if self.site == "tiny.cc"
            && rx!(r"^/(?:url|example|help|tools|qrcodes|api|contact|terms|domains|app)$")
                .is_match(u.path())
        {
            return Err(Error::NotFound);
        }
        let mut current = u.clone();
        for i in 0..=5 {
            let p = self.request(&current, &HeaderMap::new(), None, self.site == "thinfi.com")?;
            if let Some(target) = p.location {
                if self.site == "tr.link" && i >= 3 {
                    return Err(Error::Protocol);
                }
                if matches!(self.site, "tr.link" | "13dl.net")
                    && site_host(&target).and_then(family) == Some(self.site)
                {
                    current = target;
                    continue;
                }
                self.push(Entry::new(target));
                return Ok(());
            }
            return match self.site {
                "thinfi.com" => self.thinfi(&p),
                "tr.link" => self.tr_link(&p, leaf(u)),
                "tiny.cc"
                    if rx!(r"we weren't able to locate that URL|Please double check your link")
                        .is_match(&p.body) =>
                {
                    Err(Error::NotFound)
                }
                _ => Err(Error::Protocol),
            };
        }
        Err(Error::Protocol)
    }

    fn thinfi(&mut self, p: &Page) -> Result<()> {
        if rx!(r#"name=["']password["']"#).is_match(&p.body) {
            let pass = self
                .options
                .password
                .as_deref()
                .ok_or(Error::PasswordRequired)?;
            let body = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("submit", "submit")
                .append_pair("password", pass)
                .finish();
            let page = self.request(&p.url, &form(&p.url), Some(body), false)?;
            self.push(Entry::new(page.location.ok_or(Error::PasswordRequired)?));
            return Ok(());
        }
        self.add(required(rx!(r#"<meta[^>]+http-equiv=["']Refresh["'][^>]+content=["']\d+;\s*URL=(https?://[^"']+)"#),&p.body)?)
    }

    fn tr_link(&mut self, p: &Page, alias: &str) -> Result<()> {
        let csrf = required(rx!(r"app\['csrf'\]\s*=\s*'([^']+)'"), &p.body)?;
        let token = required(rx!(r"app\['token'\]\s*=\s*'([^']+)'"), &p.body)?;
        let mut api = join(&p.url, "/links/go2")?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| Error::Io)?
            .as_millis()
            .to_string();
        api.query_pairs_mut().extend_pairs([
            ("alias", alias),
            ("csrf", csrf),
            ("token", token),
            ("_", &stamp),
        ]);
        let page = self.request(&api, &ajax(&p.url), None, false)?;
        let data = json(&page.body)?;
        if let Ok(raw) = field(&data["url"]) {
            let mut target = url(raw)?;
            if target.host_str() == p.url.host_str() {
                target = self
                    .request(&target, &HeaderMap::new(), None, false)?
                    .location
                    .ok_or(Error::Protocol)?;
            }
            self.push(Entry::new(target));
        } else {
            let content = required(
                rx!(r#"<div class\s*=\s*["']destination-content["']>(.*?)</div>"#),
                &p.body,
            )?;
            for link in extract_href_urls(content, &api)
                .into_iter()
                .chain(extract_plaintext_urls(content, None))
            {
                self.push(Entry::new(link));
            }
        }
        Ok(())
    }
}
