use super::{
    Crawler, Entry, Error, HashSet, Page, Result, Site, Url, decode, extract_href_urls,
    extract_plaintext_urls, first, is_container, join, leaf, on_domain, parse_http_url, required,
    rx, size, title, url, values,
};
use jd_form::{DocumentParser, FormPart, ParsedForm, form_data, method::Method};

fn forms(s: &str) -> Result<Vec<ParsedForm>> {
    DocumentParser::new()
        .map_err(|_| Error::Protocol)?
        .forms(s)
        .map_err(|_| Error::Protocol)
}
fn refresh(s: &str) -> Option<&str> {
    first(
        rx!(r#"http-equiv\s*=\s*["']refresh["'][^>]*?url\s*=\s*([^"']+)"#),
        s,
    )
}
impl Crawler<'_> {
    pub(super) fn forward(&mut self, p: &Page) -> Result<()> {
        let mut current = p;
        let mut next;
        for _ in 0..5 {
            if let Some(target) = &current.location {
                self.push(Entry::new(target.clone()));
                return Ok(());
            }
            let s = &current.body;
            if rx!(r"(zSimpleThemeB|Zing70B)/images/\d+\.png").is_match(s) {
                return Err(Error::CaptchaRequired);
            }
            let raw = refresh(s)
                .or_else(|| {
                    first(
                        rx!(r#"<a href="([^"]+)" rel="noreferrer" id="autoclick""#),
                        s,
                    )
                })
                .or_else(|| {
                    first(
                        rx!(r#"<a href="([^"]+)"[^>]*>\s*Show your URL download"#),
                        s,
                    )
                })
                .or_else(|| first(rx!(r#"<iframe id="idIframe"[^<]*src="([^"]+)"#), s));
            let Some(raw) = raw else {
                if self.site == Site::Link {
                    return Err(Error::CaptchaRequired);
                }
                self.title = first(rx!(r#"name="twitter:title" content="([^"]+)"#), s).map(decode);
                for link in values(rx!(r#"<a href="(https?://[^"]+)" target="_?blank""#), s) {
                    self.add(link)?;
                }
                return Ok(());
            };
            let target = join(&current.url, raw)?;
            if !self.allowed(&target) {
                self.push(Entry::new(target));
                return Ok(());
            }
            next = self.get(&target)?;
            current = &next;
        }
        Err(Error::Protocol)
    }

    pub(super) fn ace(&mut self, p: &Page) -> Result<()> {
        self.title = title(&p.body).map(|s| {
            s.trim_start_matches("Download")
                .trim_end_matches("- MirrorAce")
                .trim()
                .to_owned()
        });
        let mut seen = HashSet::new();
        for raw in values(
            rx!(r#"["'](https?://mirrorace\.(?:com|org)/m/[a-z0-9]+/\d+\?t=[^"']+)"#),
            &p.body,
        )
        .filter(|s| seen.insert(*s))
        .take(self.options.max_pages)
        {
            if self.full() {
                break;
            }
            let page = self.get(&url(raw)?)?;
            if let Some(target) = page.location {
                self.push(Entry::new(target));
                continue;
            }
            let target = url(required(
                rx!(r#"<a class="uk-button[^"]*"\s*href="(https?://[^"]+&(?:amp;)?k=[^"]+)""#),
                &page.body,
            )?)?;
            if self.allowed(&target) {
                if let Some(dest) = self.request(&target, None, false)?.location {
                    self.push(Entry::new(dest));
                }
            } else {
                self.push(Entry::new(target));
            }
        }
        Ok(())
    }

    fn submit(&mut self, p: &Page, form: &ParsedForm) -> Result<Page> {
        let mut target = match form.action.as_deref().filter(|x| !x.is_empty()) {
            Some(raw) => join(&p.url, raw)?,
            None => p.url.clone(),
        };
        if target.origin() != p.url.origin() {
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
        if form.method == Method::Post {
            self.request(&target, Some(data), true)
        } else {
            if !data.is_empty() {
                target.set_query(Some(&data));
            }
            self.get(&target)
        }
    }

    pub(super) fn mirrored(&mut self, p: &Page) -> Result<()> {
        if self.source.path().starts_with("/multilinks/") {
            for target in extract_plaintext_urls(&p.body, None)
                .into_iter()
                .chain(extract_href_urls(&p.body, &p.url))
            {
                if self.allowed(&target)
                    && is_container(&target)
                    && !target.path().starts_with("/multilinks/")
                {
                    self.push(Entry::new(target));
                }
            }
            return Ok(());
        }
        self.title = title(&p.body).map(|s| {
            rx!(r"(\.[a-z0-9]+)+$")
                .replace_all(s.trim_end_matches(" - Mirrored.to"), "")
                .into_owned()
        });
        let bytes =
            first(rx!(r"<span>([\d.]+ [MBTGK]+)</span><br"), &p.body).and_then(|x| size(x, None));
        let mut page = None;
        if let Some(f) = forms(&p.body)?
            .iter()
            .find(|f| rx!(r"c[_-]click|dl_form").is_match(&f.html))
        {
            page = Some(self.submit(p, f)?);
        }
        for re in [
            rx!(r#""([^"]+&dl=0)""#),
            rx!(r#""(/m(?:ir)?stats?\.php\?uid=[^"]+)""#),
        ] {
            let current = page.as_ref().unwrap_or(p);
            if let Some(raw) = first(re, &current.body) {
                page = Some(self.get(&join(&current.url, raw)?)?);
            }
        }
        let current = page.as_ref().unwrap_or(p);
        if current.body.contains("Sorry, no download links available") {
            return Err(Error::NotFound);
        }
        for f in forms(&current.body)?
            .iter()
            .filter(|f| {
                f.action
                    .as_deref()
                    .is_some_and(|a| rx!(r"/(downlink[./]|out_url)").is_match(a))
            })
            .take(self.options.max_pages)
        {
            if self.full() {
                break;
            }
            let out = self.submit(current, f)?;
            self.mirror_target(&out, bytes)?;
        }
        if self.items.is_empty() {
            for raw in values(
                rx!(r#"["'](/(?:getlink/[^"']+|hosts/[^"']+|[^/"']+=[a-z0-9]{25,32}))["']"#),
                &current.body,
            )
            .take(self.options.max_pages)
            {
                if self.full() {
                    break;
                }
                let out = self.get(&join(&current.url, raw)?)?;
                self.mirror_target(&out, bytes)?;
            }
        }
        if self.items.is_empty() {
            self.mirror_target(current, bytes)?;
        }
        Ok(())
    }
    fn mirror_target(&mut self, p: &Page, bytes: Option<u64>) -> Result<()> {
        let mut targets = Vec::new();
        if let Some(target) = &p.location {
            targets.push(target.clone());
        }
        let plain = rx!(
            r#"(?:<code>\s*|redirecturl">|Please <a href=["']?|<a href=)(https?://[^"'<>\s]+)"#
        );
        let linked = rx!(
            r#"(?:highlight[^>]*>\s*<a\s+href\s*=\s*|<a href=)["'](https?://[^"']+)["']\s*(?:target|<)"#
        );
        for raw in values(plain, &p.body).chain(values(linked, &p.body)) {
            targets.push(url(raw)?);
        }
        if let Some(raw) = refresh(&p.body).and_then(|s| s.split_once('=').map(|(_, v)| v)) {
            targets.push(url(raw)?);
        }
        if targets.is_empty() {
            let uid = self
                .source
                .query()
                .and_then(|q| q.strip_prefix("uid="))
                .ok_or(Error::Protocol)?;
            for raw in values(rx!(r#"["'](/[^/"']+/[a-z0-9]{8}/[^"']+)["']"#), &p.body)
                .filter(|s| s.contains(uid))
                .take(self.options.max_pages)
            {
                let out = self.request(&join(&p.url, raw)?, None, false)?;
                if let Some(t) = out.location {
                    targets.push(t);
                } else if let Some(s) = first(
                    rx!(r#"(?:Please <a href=["']?|redirecturl">)(https?://[^"'<>\s]+)"#),
                    &out.body,
                ) {
                    targets.push(url(s)?);
                }
            }
        }
        for t in targets {
            if !self.allowed(&t) {
                self.push(Entry::new(t).with_name(self.title.clone()).with_size(bytes));
            }
        }
        Ok(())
    }

    pub(super) fn multi(&mut self, p: &Page) -> Result<()> {
        if self.source.path().contains("/project/") {
            let id = leaf(self.source);
            self.title = Some(
                first(rx!(r#"Show files in the project ([^"]+)"#), &p.body).map_or_else(
                    || id.to_owned(),
                    |s| decode(s).replace(&format!(" ({id})"), ""),
                ),
            );
            for raw in values(rx!(r"(/[a-f0-9]{32})"), &p.body) {
                if raw.trim_start_matches('/') != id {
                    self.push(Entry::new(join(&p.url, raw)?));
                }
            }
            return Ok(());
        }
        let mut page;
        let mut current = p;
        for _ in 0..4 {
            let Some(raw) = refresh(&current.body).or_else(|| {
                first(
                    rx!(r"window\.opener\.location\s*=\s*'([^']+)'"),
                    &current.body,
                )
            }) else {
                break;
            };
            page = self.get(&join(&current.url, raw)?)?;
            current = &page;
        }
        let path = current
            .url
            .path()
            .replace("/en/download/", "/download/")
            .replace("/download/", "/en/mirror/");
        let token = first(
            rx!(r#"_csrf_token"\s*value\s*=\s*"([^"]+)""#),
            &current.body,
        );
        let mirror = if path != current.url.path() || token.is_some() {
            let data = token.map(|t| {
                url::form_urlencoded::Serializer::new(String::new())
                    .append_pair("_csrf_token", t)
                    .finish()
            });
            Some(self.request(&join(&current.url, &path)?, data, true)?)
        } else {
            None
        };
        let page = mirror.as_ref().unwrap_or(current);
        let s = &page.body;
        let name = first(
            rx!(r"<title>\s*(?:Download|Mirror list)\s*(.*?)\s*-\s*Mirror"),
            s,
        )
        .or_else(|| {
            first(
                rx!(r#"name="description"\s+content="Download\s*(.*?)\s*\("#),
                s,
            )
        })
        .or_else(|| {
            first(
                rx!(r"<title>\s*(?:Download|Mirror list)\s*(.*?)\s*-\s*Mirror"),
                &p.body,
            )
        })
        .or_else(|| first(rx!(r#"[a-z0-9]{32}[/_]([^/?]+)$"#), self.source.as_str()))
        .map(decode);
        let bytes_re = rx!(r"(?:Size\s*:\s*|\()([\d.]+\s*[GMK]iB)");
        let bytes = first(bytes_re, s)
            .or_else(|| first(bytes_re, &p.body))
            .and_then(|x| size(x, None));
        let attr = rx!(r#"\slink\s*=\s*"([^"]+)""#);
        let re = if attr.is_match(s) {
            attr
        } else {
            rx!(r#"\shref\s*=\s*"([^"]+)""#)
        };
        for raw in values(re, s) {
            if self.full() {
                break;
            }
            let Some(mut target) = parse_http_url(raw, Some(&page.url)) else {
                continue;
            };
            if self.allowed(&target) && target.path().contains("/redirect-to-host/") {
                target = self.multi_redirect(target)?;
            }
            if !self.allowed(&target)
                && (raw.starts_with("http") || raw.contains("/redirect-to-host/"))
            {
                self.push(Entry::new(target).with_name(name.clone()).with_size(bytes));
            }
        }
        Ok(())
    }
    fn multi_redirect(&mut self, mut target: Url) -> Result<Url> {
        for _ in 0..5 {
            let p = self.request(&target, None, false)?;
            let next = if let Some(t) = p.location {
                t
            } else {
                join(&p.url, refresh(&p.body).ok_or(Error::Protocol)?)?
            };
            if next
                .host_str()
                .is_some_and(|h| on_domain(h, "multinews.me"))
            {
                continue;
            }
            if !self.allowed(&next) {
                return Ok(next);
            }
            target = next;
        }
        Err(Error::Protocol)
    }
}
