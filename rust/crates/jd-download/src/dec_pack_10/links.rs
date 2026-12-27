use super::{
    Crawler, Entry, Error, HeaderMap, HeaderValue, Page, Result, Url, ajax, decode,
    extract_href_urls, extract_plaintext_urls, field, first, header, join, json, leaf, on_domain,
    referer_headers, routes, rx, site_host, url, values,
};
use jd_form::{DocumentParser, FormPart, form_data, method::Method};

impl Crawler<'_> {
    pub(super) fn unwrap_link(&mut self, u: &Url) -> Result<()> {
        let raw = &u[url::Position::BeforePath..];
        let raw = raw
            .strip_prefix("/?")
            .or_else(|| raw.strip_prefix('/'))
            .ok_or(Error::InvalidUrl)?;
        if rx!(r"^ftp://").is_match(raw) {
            return Err(Error::Unsupported);
        }
        if rx!(r"^https?://").is_match(raw) {
            self.add(raw)
        } else {
            self.add(&format!("{}://{raw}", u.scheme()))
        }
    }
    pub(super) fn short(&mut self, u: &Url) -> Result<()> {
        let p = self.request(u, &HeaderMap::new(), None, false)?;
        self.push(Entry::new(p.location.ok_or(
            if self.site == "nfile.cc" {
                Error::Protocol
            } else {
                Error::NotFound
            },
        )?));
        Ok(())
    }
    pub(super) fn anime(&mut self, p: &Page) -> Result<()> {
        self.title = p.url.query_pairs().next().map(|(_, v)| v.into_owned());
        for link in extract_href_urls(&p.body, &p.url) {
            if site_host(&link) == Some("nifteam.info")
                && link.path().eq_ignore_ascii_case("/link.php")
            {
                self.push(Entry::new(link));
            }
        }
        if self.items.is_empty() {
            return Err(Error::NotFound);
        }
        Ok(())
    }
    pub(super) fn nima(&mut self, u: &Url) -> Result<()> {
        let p = self.request(u, &HeaderMap::new(), None, true)?;
        if let Some(dest) = p.location {
            if !u.path().starts_with("/go/") {
                return Err(Error::Unsupported);
            }
            self.push(Entry::new(dest));
            return Ok(());
        }
        self.title = first(rx!(r"<title>NIMA4K - ([^<]+)</title>"), &p.body).map(decode);
        let pass = first(rx!(r"<strong>Passwort:</strong>\s*([^<]+)<"), &p.body)
            .map(|s| s.trim().to_owned());
        for raw in values(
            rx!(r#"<a[^>]+href="([^"]+)"[^>]+class="[^"]*btn btn-orange dl-button"#),
            &p.body,
        )
        .take(self.options.max_items)
        {
            let mut dest = join(&p.url, raw)?;
            if dest.path().starts_with("/go/") && site_host(&dest) == Some(self.site) {
                let page = self.request(&dest, &HeaderMap::new(), None, true)?;
                dest = page.location.unwrap_or(page.url);
            }
            self.push(Entry::new(dest).with_password(pass.clone()));
        }
        if p.url != *u && u.path().starts_with("/go/") {
            self.push(Entry::new(p.url));
        }
        Ok(())
    }
    pub(super) fn releases(&mut self, p: &Page) -> Result<()> {
        for raw in values(rx!(r#""(https?://[^<>"]+)">DOWNLOAD</a>"#), &p.body)
            .take(self.options.max_items)
        {
            let link = url(raw)?;
            if link.host_str().is_some_and(|s| on_domain(s, self.site)) {
                let result = self.request(&link, &HeaderMap::new(), None, false)?;
                if let Some(dest) = result.location {
                    self.push(Entry::new(dest));
                }
            } else {
                self.push(Entry::new(link));
            }
        }
        for block in values(rx!(r"(<(?:iframe|embed).*?</(?:iframe|embed)>)"), &p.body) {
            for link in extract_href_urls(block, &p.url) {
                self.push(Entry::new(link));
            }
        }
        Ok(())
    }
    pub(super) fn ink(&mut self, u: &Url) -> Result<()> {
        let mut p = self.request(u, &HeaderMap::new(), None, false)?;
        if p.location.is_some() {
            return Err(Error::NotFound);
        }
        for _ in 0..2 {
            if p.body.contains("/captcha.php") {
                return Err(Error::CaptchaRequired);
            }
            let Some(dest) = first(
                rx!(r#"window\.location\.href\s*=\s*"(https?://[^"]+)"#),
                &p.body,
            ) else {
                break;
            };
            if !dest.contains(leaf(u)) {
                return self.add(dest);
            }
            p = self.get(&url(dest)?)?;
        }
        let data = if let Some(s) = first(rx!(r#"data\s*:\s*"([^"]+)""#), &p.body) {
            s.to_owned()
        } else {
            let fields: Vec<_> = values(
                rx!(r"\b((?:token|uri|key|pub|r|pubkey|codec|api)=[a-z0-9]+)"),
                &p.body,
            )
            .collect();
            if fields.len() < 3 {
                return Err(if p.body.contains("/api/captchafront") {
                    Error::NotFound
                } else {
                    Error::Protocol
                });
            }
            fields.join("&")
        };
        let answer = self.request(
            &join(&p.url, "/api/pass.php")?,
            &ajax(&p.url),
            Some(data),
            false,
        )?;
        self.add(&answer.body).map_err(|_| Error::NotFound)
    }
    pub(super) fn exclusive(&mut self, p: &Page) -> Result<()> {
        if !p.body.contains("dle_skin") {
            return Err(Error::Protocol);
        }
        if !p.body.contains("og:title") {
            return Err(Error::NotFound);
        }
        let form = self.request(
            &join(&p.url, "/engine/ajax/getlink2.php")?,
            &referer_headers(&p.url),
            None,
            true,
        )?;
        if form.body.contains("getlink") {
            Err(Error::CaptchaRequired)
        } else {
            Err(Error::Protocol)
        }
    }
    pub(super) fn post_links(&mut self, u: &Url) -> Result<()> {
        if rx!(r"^/(category|linkex|feed|\d{4}|tag|free-desktop-strippers|list-of-.+|how-to-download-files|siterips)/?$").is_match(u.path()){return Err(Error::NotFound)}
        let p = self.get(u)?;
        let html = &p.body;
        if rx!(r">Page not found \(404\)<|>403 Forbidden<|No htmlCode read").is_match(html) {
            return Err(Error::NotFound);
        }
        let heading =
            first(rx!(r#"<h1 class="post-title[^"]*">(.*?)</h1>"#), html).ok_or(Error::NotFound)?;
        let mut name = decode(&heading.replace("&#8211;", "-"));
        if let Some(c) =
            rx!(r"<p>\s*<strong>(.*?)</strong>\s*<br[/\s]+>\s*<em>(Released:)?").captures(html)
        {
            let precise = decode(&rx!(r"<.*?>").replace_all(&c[1], "").replace("&#8211;", "-"));
            name = if c.get(2).is_some() {
                format!(
                    "{} - {precise}",
                    name.rsplit_once('-')
                        .map_or(name.as_str(), |(s, _)| s.trim())
                )
            } else {
                precise
            };
        }
        if html.contains("category-clips") {
            name = name.replacen(" - ", " - Clips - ", 1);
        }
        if html.contains("category-siterips") && !name.to_lowercase().contains("siterip") {
            name.push_str(" - SiteRip");
        }
        self.title = Some(name);
        let download = first(rx!(r">Download:?</(.*?)</div>"), html);
        let fallback = rx!(
            r#"<h[12] class="post-title[^"]*">(.*?)(?:function validatecomment|class="comments")"#
        );
        let block = download.or_else(|| first(fallback, html)).unwrap_or(html);
        let mut previews = first(
            rx!(r#">\s*All Previews\s*:.*?(<div[^>]*id\s*=\s*"download"[^>]*>.*?</div>)"#),
            html,
        )
        .map(|s| extract_plaintext_urls(s, None))
        .unwrap_or_default();
        for link in extract_plaintext_urls(block, None) {
            if link
                .host_str()
                .is_some_and(|h| routes::blog(h.trim_start_matches("www.")))
            {
                continue;
            }
            if link
                .host_str()
                .is_some_and(|h| on_domain(h, "pixhost.to") || on_domain(h, "pixhost.cc"))
                && rx!(r"^/(show|gallery)/").is_match(link.path())
            {
                previews.push(link);
            } else if !previews.contains(&link) {
                self.push(Entry::new(link));
            }
        }
        if self.items.is_empty() {
            for link in previews {
                self.push(Entry::new(link));
            }
        }
        if (self.items.is_empty()
            || html.contains("All Previews:")
            || u.fragment() != Some("nocaptcha"))
            && rx!(r"recaptcha_key|captcha_required|g-recaptcha").is_match(html)
        {
            return Err(Error::CaptchaRequired);
        }
        Ok(())
    }
    pub(super) fn nfo(&mut self, mut p: Page) -> Result<()> {
        let found = values(rx!(r"(<form\b.*?</form>)"), &p.body)
            .find(|s| rx!(r"Click to Show Links|>\s*Download Links").is_match(s));
        if let Some(form) = found {
            p = self.submit(&p, form, false)?;
        }
        for link in extract_plaintext_urls(&p.body, None) {
            if !matches!(site_host(&link), Some("scene-rls.net" | "scene-rls.com")) {
                self.push(Entry::new(link));
            }
        }
        Ok(())
    }
    pub(super) fn oii(&mut self, p: &Page) -> Result<()> {
        if rx!(r#"id=["'](?:link-view|verificationFormm)|data-sitekey"#).is_match(&p.body) {
            return Err(Error::CaptchaRequired);
        }
        if p.body.len() < 100 {
            return Err(Error::NotFound);
        }
        let form = values(rx!(r"(<form\b.*?</form>)"), &p.body)
            .find(|s| s.contains("ad_form_data"))
            .ok_or(Error::Unsupported)?;
        if let Some(seconds) = first(rx!(r#"id="timer"[^>]*>(\d{1,2})</span>"#), &p.body)
            .and_then(|s| s.parse::<u8>().ok())
        {
            for _ in 0..seconds {
                if self.cancel.is_cancelled() {
                    return Err(Error::Cancelled);
                }
                self.api.pause(std::time::Duration::from_secs(1));
            }
        }
        let data = json(&self.submit(p, form, true)?.body)?;
        if data["message"] == "Access Denied." {
            return Err(Error::RateLimited(None));
        }
        self.add(field(&data["url"])?)
    }
    fn submit(&mut self, p: &Page, html: &str, xhr: bool) -> Result<Page> {
        let forms = DocumentParser::new()
            .map_err(|_| Error::Protocol)?
            .forms(html)
            .map_err(|_| Error::Protocol)?;
        let form = forms.first().ok_or(Error::Protocol)?;
        let action = form
            .action
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(if xhr { "/links/go1" } else { p.url.as_str() });
        let mut dest = join(&p.url, action)?;
        if dest.origin() != p.url.origin() {
            return Err(Error::Restricted);
        }
        let mut fields = Vec::new();
        for part in form_data(&form.fields, None) {
            let FormPart::Variable { key, value } = part else {
                return Err(Error::Unsupported);
            };
            fields.push(format!("{key}={}", value.unwrap_or_default()));
        }
        let data = fields.join("&");
        let post = if form.method == Method::Post {
            Some(data)
        } else {
            dest.set_query(Some(&data));
            None
        };
        let mut headers = referer_headers(&p.url);
        if xhr {
            headers = ajax(&p.url);
            headers.insert(
                header::ORIGIN,
                HeaderValue::from_str(&p.url.origin().ascii_serialization())
                    .map_err(|_| Error::Protocol)?,
            );
            if let Some(cookies) = self.cookies.header_for(&p.url)
                && let Ok(s) = cookies.to_str()
                && let Some(token) = first(rx!(r"(?:^|;\s*)csrfToken=([^;]+)"), s)
            {
                headers.insert(
                    "x-csrf-token",
                    HeaderValue::from_str(token).map_err(|_| Error::Protocol)?,
                );
            }
        }
        self.request(&dest, &headers, post, true)
    }
}
