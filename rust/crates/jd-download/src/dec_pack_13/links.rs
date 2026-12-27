use super::{
    Crawler, Entry, Error, HashSet, HeaderMap, HeaderValue, Page, Result, Url, decode,
    extract_href_urls, extract_plaintext_urls, field, first, header, join, json, leaf,
    referer_headers, required, rx, site_host, title, url, values,
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD},
};
use percent_encoding::percent_decode_str;

fn unpack(raw: &str) -> Result<Vec<u8>> {
    [STANDARD, URL_SAFE, STANDARD_NO_PAD, URL_SAFE_NO_PAD]
        .into_iter()
        .find_map(|e| e.decode(raw).ok())
        .ok_or(Error::Protocol)
}

impl Crawler<'_> {
    pub(super) fn shot(&mut self, u: &Url) -> Result<()> {
        let (_, raw) = u
            .query()
            .and_then(|q| q.split_once("&url="))
            .ok_or(Error::Unsupported)?;
        let data = unpack(
            &percent_decode_str(raw)
                .decode_utf8()
                .map_err(|_| Error::Protocol)?,
        )?;
        self.add(std::str::from_utf8(&data).map_err(|_| Error::Protocol)?)
    }
    pub(super) fn short(&mut self, u: &Url) -> Result<()> {
        let mut dest = self.request(u, &HeaderMap::new(), None, false)?.location;
        if self.site == "shooshtime.com"
            && dest
                .as_ref()
                .is_none_or(|v| site_host(v) == Some(self.site))
        {
            return self.add(&u.as_str().replace('_', "-"));
        }
        if self.site == "urlcut.com"
            && let Some(v) = &dest
            && site_host(v) == Some(self.site)
        {
            dest = self.request(v, &HeaderMap::new(), None, false)?.location;
        }
        let v = dest.ok_or(Error::NotFound)?;
        if self.site == "urlcut.com" {
            match v.path() {
                "/abuse.html" => return Err(Error::NotFound),
                "/password.html" => return Err(Error::PasswordRequired),
                _ => {}
            }
        }
        self.push(Entry::new(v));
        Ok(())
    }
    pub(super) fn books(&mut self, u: &Url) -> Result<()> {
        self.get(&url("https://hoerbuch.us/wp/")?)?;
        let p = self.request(u, &HeaderMap::new(), None, u.path().starts_with("/wp/"))?;
        if p.body.contains("404 error - Page not found") {
            return Err(Error::NotFound);
        }
        if !p.url.path().contains("/folder_") {
            if u.path().starts_with("/wp/") {
                return Err(Error::NotFound);
            }
            self.push(Entry::new(p.location.ok_or(Error::NotFound)?));
            return Ok(());
        }
        for raw in values(rx!(r#"on\.png.*?href=["'](https?://[^"']+)"#), &p.body)
            .take(self.options.max_pages)
        {
            if self.full() {
                break;
            }
            let mut v = url(raw)?;
            if site_host(&v) == Some(self.site) {
                v = self
                    .request(&v, &referer_headers(&p.url), None, false)?
                    .location
                    .ok_or(Error::NotFound)?;
            }
            self.push(Entry::new(v));
        }
        Ok(())
    }
    pub(super) fn sat(&mut self, mut p: Page) -> Result<()> {
        if let Some(v) = first(rx!(r#"location\.replace\(["'](https?://[^"']+)"#), &p.body) {
            p = self.get(&url(v)?)?;
        }
        let v = extract_href_urls(&p.body, &p.url)
            .into_iter()
            .chain(extract_plaintext_urls(&p.body, None))
            .find(|v| rx!(r"^/download/\d+").is_match(v.path()))
            .ok_or(Error::Protocol)?;
        let page = self.get(&v)?;
        self.add(required(
            rx!(r#"window\.location\.href\s*=\s*["'](https?://[^"']+)"#),
            &page.body,
        )?)
    }
    pub(super) fn movies(&mut self, s: &str) -> Result<()> {
        self.title = first(
            rx!(r#"title_release_before_title["']></div>\s*<h2>([^<]+)"#),
            s,
        )
        .or_else(|| first(rx!(r"<title>RapidMoviez\s+-\s+([^<]+)"), s))
        .map(|t| decode(t.trim()));
        for v in values(rx!(r"<!--sse-->(https?://[^<]+)<!--/sse-->"), s) {
            self.add(v)?;
        }
        if self.items.is_empty() {
            for v in values(rx!(r#"(https?://[^/"]+/data/images/movies/[^<>"']+)"#), s) {
                self.add(&v.replacen("http://", "https://", 1))?;
            }
        }
        Ok(())
    }
    pub(super) fn release(&mut self, p: &Page) -> Result<()> {
        let s = &p.body;
        let removed = rx!(
            r"404 Page Not Found|Sorry, but you are looking for something that isn't here|Links have been removed due to DMCA"
        );
        if s.encode_utf16().take(200).count() < 200
            || removed.is_match(s)
            || rx!(r"/feed(?:back)?/").is_match(p.url.path())
        {
            return Err(Error::NotFound);
        }
        self.title =
            first(rx!(r"<strong>Release:</strong>\s*([^<]+)"), s).map(|t| decode(t.trim()));
        if let Some(html) = first(rx!(r#"<div class=["']download["']>(.*?)</div>"#), s) {
            self.external(html, &p.url);
        } else {
            for v in values(
                rx!(
                    r#"src="/wp-content/uploads/music\.png"[^>]*>\s*<a href="(https?://[^/]+/music/[^"]+)""#
                ),
                s,
            ) {
                self.add(v)?;
            }
        }
        Ok(())
    }
    fn external(&mut self, s: &str, base: &Url) {
        for v in extract_href_urls(s, base)
            .into_iter()
            .chain(extract_plaintext_urls(s, None))
        {
            if site_host(&v) != Some(self.site)
                && !(self.site == "scnlog.me"
                    && matches!(site_host(&v), Some("scnlog.eu" | "scnlog.life")))
            {
                self.push(Entry::new(v));
            }
        }
    }
    pub(super) fn mirrors(&mut self, p: &Page) -> Result<()> {
        let s = &p.body;
        if s.contains("/images/404.png") {
            return Err(Error::NotFound);
        }
        self.title = title(s).or_else(|| Some(leaf(&p.url).replace('-', " ")));
        if self.title.as_deref() == Some("Access Restricted")
            || s.contains("unavailable in your region")
        {
            return Err(Error::Restricted);
        }
        let film = required(rx!(r"filmId\s*=\s*(\d+)"), s)?;
        let mut pt = required(rx!(r#"window\.__pt\s*=\s*"([^"]+)""#), s)?.to_owned();
        let mut pk = first(rx!(r#"window\.__pk\s*=\s*"([^"]+)""#), s).map(str::to_owned);
        let mut seen = HashSet::new();
        let mut headers = referer_headers(&p.url);
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://sextb.net"),
        );
        headers.insert(
            "x-requested-with",
            HeaderValue::from_static("XMLHttpRequest"),
        );
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/x-www-form-urlencoded"),
        );
        let mut vip = false;
        for id in values(rx!(r#"data-id="(\d+)""#), s)
            .filter(|id| seen.insert(*id))
            .take(self.options.max_pages)
        {
            if self.full() {
                break;
            }
            let body = url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs([("episode", id), ("filmId", film), ("pt", &pt)])
                .finish();
            let data = json(
                &self
                    .request(&join(&p.url, "/ajax/player")?, &headers, Some(body), false)?
                    .body,
            )?;
            let html = if let Some(raw) = data["player_enc"].as_str() {
                let key = pk
                    .as_deref()
                    .filter(|k| !k.is_empty())
                    .ok_or(Error::Protocol)?;
                let decoded = unpack(raw)?
                    .into_iter()
                    .zip(key.encode_utf16().cycle())
                    .map(|(b, k)| u16::from_le_bytes([b, if b > 127 { 255 } else { 0 }]) ^ k)
                    .collect::<Vec<_>>();
                pk = data["next_pk"].as_str().map(str::to_owned);
                data["next_pt"]
                    .as_str()
                    .unwrap_or_default()
                    .clone_into(&mut pt);
                String::from_utf16(&decoded).map_err(|_| Error::Protocol)?
            } else {
                field(&data["player"])?.to_owned()
            };
            if rx!(r"This is a server for VIP Members").is_match(&html) {
                vip = true;
            }
            self.external(&html, &p.url);
        }
        if vip && self.items.is_empty() {
            return Err(Error::AccountRequired);
        }
        Ok(())
    }
}
