use super::{
    Crawler, Entry, Error, HashSet, HeaderMap, HeaderValue, Page, Pattern, Result, Url, decode,
    extract_plaintext_urls, family, field, first, header, join, json, parse_http_url,
    referer_headers, required, rx, site_host, url, values,
};
use jd_form::{DocumentParser, FormPart, form_data, method::Method};
fn encoded(pairs: &[(&str, &str)]) -> String {
    url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs)
        .finish()
}
impl Crawler<'_> {
    fn post(&mut self, p: &Page, path: &str, data: String, xhr: bool) -> Result<Page> {
        let mut headers = referer_headers(&p.url);
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/x-www-form-urlencoded"),
        );
        if xhr {
            headers.insert(
                "x-requested-with",
                HeaderValue::from_static("XMLHttpRequest"),
            );
        }
        let target = join(&p.url, path)?;
        if target.origin() != p.url.origin() {
            return Err(Error::Restricted);
        }
        self.request(&target, &headers, Some(data), true)
    }
    fn submit(&mut self, p: &Page, marker: &Pattern, password: bool) -> Result<Page> {
        let raw = values(rx!(r"(<form\b.*?</form>)"), &p.body)
            .find(|s| marker.is_match(s))
            .ok_or(Error::Protocol)?;
        let f = DocumentParser::new()
            .map_err(|_| Error::Protocol)?
            .forms(raw)
            .map_err(|_| Error::Protocol)?
            .into_iter()
            .next()
            .ok_or(Error::Protocol)?;
        let mut action = match f.action.as_deref() {
            None | Some("") => p.url.clone(),
            Some(raw) => join(&p.url, raw)?,
        };
        if action.origin() != p.url.origin() {
            return Err(Error::Restricted);
        }
        let mut data = Vec::new();
        for part in form_data(&f.fields, None) {
            let FormPart::Variable { key, value } = part else {
                return Err(Error::Unsupported);
            };
            if !password || key != "pwd" {
                data.push(format!("{key}={}", value.unwrap_or_default()));
            }
        }
        if password {
            if f.method != Method::Post {
                return Err(Error::Restricted);
            }
            data.push(encoded(&[(
                "pwd",
                self.options
                    .password
                    .as_deref()
                    .ok_or(Error::PasswordRequired)?,
            )]));
        }
        if f.method == Method::Post {
            self.post(p, action.as_str(), data.join("&"), false)
        } else {
            action.set_query(Some(&data.join("&")));
            self.get(&action)
        }
    }
    pub(super) fn paste(&mut self, u: &Url) -> Result<()> {
        let mut p = self.get(u)?;
        if !p.url.path().contains(u.path()) {
            return Err(Error::NotFound);
        }
        let marker = rx!("Enter Access Password");
        if marker.is_match(&p.body) {
            if u.origin() != p.url.origin() {
                return Err(Error::Restricted);
            }
            p = self.submit(&p, marker, true)?;
            if marker.is_match(&p.body) {
                return Err(Error::PasswordRequired);
            }
        }
        let article = first(rx!(r"<article\b[^>]*>(.*?)</article"), &p.body).unwrap_or(&p.body);
        for link in extract_plaintext_urls(article, None) {
            if site_host(&link).and_then(family) != Some(self.site) {
                self.push(Entry::new(link));
            }
        }
        Ok(())
    }
    pub(super) fn protected(&mut self, u: &Url) -> Result<()> {
        if u.query().is_some() {
            let p = self.request(u, &HeaderMap::new(), None, false)?;
            let target = p
                .location
                .or_else(|| {
                    parse_http_url(
                        first(rx!(r#"location\.replace\(["']([^"']+)"#), &p.body)?,
                        None,
                    )
                })
                .ok_or(Error::NotFound)?;
            if site_host(&target) == Some(self.site) {
                return Err(Error::NotFound);
            }
            self.push(Entry::new(target));
            return Ok(());
        }
        let mut p = self.get(u)?;
        if rx!(r">\s*NotFound").is_match(&p.body) {
            return Err(Error::NotFound);
        }
        let marker = rx!("Continue to folder");
        if marker.is_match(&p.body) {
            p = self.submit(&p, marker, false)?;
        }
        let b = &p.body;
        self.title = first(rx!(r#"class=["']Encrypted-folder["'][^>]*>([^<]+)"#), b)
            .map(|s| decode(&rx!(r"\s*\[\s*\d+\.\d+[^\[]+$").replace_all(s, "")));
        let mut ids = HashSet::new();
        for id in values(rx!(r#"data-slug=["']([a-f0-9]{16})"#), b) {
            if self.full() {
                break;
            }
            if !ids.insert(id) {
                continue;
            }
            if ids.len() > 1 {
                self.wait(10)?;
            }
            let token = required(rx!(r#"var token\s*=\s*["']([^"']+)"#), b)?;
            let data = encoded(&[("token", token), ("folder", &u.path()[3..]), ("link", id)]);
            let res = self.post(&p, "/admin/Main/GetInFo", data, true)?;
            self.add(required(rx!(r"^redirect: (https?://\S+)"), &res.body)?)?;
        }
        if let Some(section) = first(
            rx!(r#"class=["']well Encrypted-box[^>]*>(.*?)</div>\s*</div>"#),
            b,
        ) {
            for link in values(rx!(r#"<a href=["'](https?://[^"']+)"#), section) {
                self.add(link)?;
            }
        }
        Ok(())
    }
    pub(super) fn stream(&mut self, u: &Url) -> Result<()> {
        let path = u.path().to_ascii_lowercase();
        let (start, endpoint, ticks) = if path.starts_with("/ps_dl_") {
            (
                url(&format!(
                    "https://www.protect-stream.com/w.php?u={}",
                    &u.path()[7..]
                ))?,
                "/secur.php",
                40,
            )
        } else if path.starts_with("/ps_sm_") {
            (u.clone(), "/secur2_sm.php", 40)
        } else {
            (u.clone(), "/secur2.php", 20)
        };
        let p = self.get(&start)?;
        let key = required(rx!(r#"var k\s*=\s*["']([^"']+)"#), &p.body)?;
        self.wait(ticks)?;
        let res = self.post(&p, endpoint, encoded(&[("k", key)]), false)?;
        let b = &res.body;
        self.add(
            first(
                rx!(r#"class=["']button["']\s*(?:href|src)\s*=\s*["'](https?://[^"']+)"#),
                b,
            )
            .or_else(|| first(rx!(r#"(?:href|src)\s*=\s*["'](https?://[^"']+)"#), b))
            .ok_or(Error::Protocol)?,
        )
    }
    pub(super) fn short(&mut self, u: &Url) -> Result<()> {
        if self.site == "revivelink.com"
            && u.query()
                .is_some_and(|q| rx!("^(contact|register|forgot|login)$").is_match(q))
        {
            return Err(Error::NotFound);
        }
        let headers = if self.site == "psa.wf" {
            referer_headers(&url("https://psa.wf/")?)
        } else {
            HeaderMap::new()
        };
        let p = self.request(
            u,
            &headers,
            None,
            !matches!(self.site, "pro.sh" | "urlcash.net"),
        )?;
        if let Some(target) = p.location {
            if !matches!(self.site, "pro.sh" | "urlcash.net") {
                return Err(Error::Unsupported);
            }
            self.push(Entry::new(target));
            return Ok(());
        }
        let b = &p.body;
        match self.site {
            "pro.sh" => self.add(required(
                rx!(r#"<a href=["'](https?://[^"']+)["'][^>]*>\s*Redirect me</a>"#),
                b,
            )?),
            "proxer.me" => {
                if b.contains("/images/misc/404.png") {
                    return Err(Error::NotFound);
                }
                let base = required(rx!(r#""replace"\s*:\s*"(http[^"]+)""#), b)?;
                let code = required(rx!(r#""code"\s*:\s*"([^"]+)""#), b)?;
                self.add(&format!("{base}{code}").replace(['\\', '#'], ""))
            }
            "q32.pw" => {
                if let Some(raw) = first(rx!(r#"class=["']link["'][^>]*>\s*<h3>([^<]+)"#), b) {
                    if raw.starts_with("http") {
                        self.add(raw)
                    } else {
                        self.add(&format!("https://{raw}"))
                    }
                } else if b.contains("domain_key") {
                    Err(Error::CaptchaRequired)
                } else {
                    Err(Error::Protocol)
                }
            }
            "urlcash.net" => self.cash(b),
            "revivelink.com"
                if rx!("An error has occurred|The article cannot be found|404 Not Found")
                    .is_match(b) =>
            {
                Err(Error::NotFound)
            }
            "protected.socadvnet.com" | "rinku.me" => Err(Error::CaptchaRequired),
            "psa.wf" => self.psa(&p),
            _ => Err(Error::Unsupported),
        }
    }
    fn psa(&mut self, p: &Page) -> Result<()> {
        let mut page = self.submit(p, rx!(r#"name=["']redirect["']"#), false)?;
        if let Some(raw) = first(rx!(r#"content=["']\d+;url=([^"']+)"#), &page.body) {
            let mut next = url(raw)?;
            if next.origin() != p.url.origin() {
                return Err(Error::Unsupported);
            }
            if let Some(extra) = first(rx!(r#"var url8j\s*=\s*["']([^"']+)"#), &page.body)
                && !raw.contains("url8j=")
            {
                next.query_pairs_mut().append_pair("url8j", extra);
            }
            page = self.get(&next)?;
        }
        let go = rx!(r#"id=["']go-link["']"#);
        if !go.is_match(&page.body) {
            return Err(Error::Unsupported);
        }
        if let Some(seconds) = first(rx!(r#"class=["']timer["'][^>]*>\s*(\d+)"#), &page.body) {
            let n = seconds.parse::<u32>().map_err(|_| Error::Protocol)?;
            if n > 120 {
                return Err(Error::RateLimited(Some(std::time::Duration::from_secs(
                    n.into(),
                ))));
            }
            self.wait(n * 4)?;
        }
        let result = self.submit(&page, go, false)?;
        self.add(field(&json(&result.body)?["url"])?)
    }
    fn cash(&mut self, b: &str) -> Result<()> {
        let clean = rx!(r#"<!--.*?-->|display: ?none;">.*?</div>|visibility:hidden>.*?<"#)
            .replace_all(b, "");
        for re in [
            rx!(r#"<meta[^>]+refresh[^>]+url=([^"'>]+)"#),
            rx!(r#"top\.location=['"]([^'"]+)"#),
            rx!(r#"linkDestUrl\s*=\s*['"]([^'"]+)"#),
            rx!(r#"<iframe[^>]*redirectframe[^>]*src=['"]([^'"]+)"#),
        ] {
            if let Some(link) = first(re, &clean) {
                return self.add(link);
            }
        }
        if b.contains("register_new.php") || b.contains("URLCash.net - An URL forwarding service") {
            return Err(Error::NotFound);
        }
        self.title = first(rx!("<strong>([^<]+)"), b).map(decode);
        for pic in values(
            rx!(r"(<a\s+[^>]+>\s*<img[^>]+/img/imagehost_unavailable[^>]+>)"),
            b,
        ) {
            let href = first(rx!(r#"href=['"]([^'"]+)"#), pic).filter(|v| {
                url(v).is_ok_and(|link| site_host(&link).and_then(family) == Some(self.site))
            });
            self.add(
                href.or_else(|| first(rx!(r#"src=['"]([^'"]+)"#), pic))
                    .ok_or(Error::Protocol)?,
            )?;
        }
        if self.items.is_empty() {
            for link in values(rx!(r#"'(http://[a-z0-9]+\.(?:image|img)[^'"]+)'"#), b) {
                self.add(link)?;
            }
        }
        Ok(())
    }
}
