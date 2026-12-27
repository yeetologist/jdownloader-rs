use super::{
    Entry, Error, Gallery, HeaderMap, HeaderValue, Page, Url, access, first, header, is_container,
    join, read_text, redirect, rx, values,
};

fn fappic(raw: &str) -> Option<String> {
    first(rx!(r"/ft/img\d+/\d+/([a-z0-9]{12})"), raw).map(|id| format!("https://fappic.com/{id}"))
}
fn gallery(path: &str) -> Option<regex::Captures<'_>> {
    rx!(r"^/(?:[a-z]{2}/)?([\w-]+)/(\d+)/([\w-]+)(?:/([^/]+))?/?$").captures(path)
}

impl Gallery<'_> {
    pub(super) fn redirect_link(&mut self, u: &Url) -> Result<(), Error> {
        self.web.check()?;
        let mut headers = HeaderMap::new();
        if self.host == "urlgalleries.com" {
            headers.insert(
                header::REFERER,
                HeaderValue::from_static("https://urlgalleries.net/"),
            );
        } else if let Some(prev) = self.web.last_url() {
            headers = crate::crawl::referer_headers(prev);
        }
        let response = self
            .web
            .api
            .get(u, &headers, self.web.cookies().header_for(u))
            .map_err(|_| Error::Network)?;
        let target = if let Some(next) = redirect(response.status(), response.headers(), u) {
            next?
        } else {
            access::status(response.status().as_u16(), self.host)?;
            if self.host == "spanking.photos" {
                return Err(Error::NotFound);
            }
            let body = read_text(response)?;
            if let Some(raw) = first(rx!(r#"var u = ['"](https?://[^'"]+)"#), &body).or_else(|| first(rx!(r#"<a href=['"](https?://[^'"]+)['"]>\s*If you are not redirected, click here"#), &body)) {
                join(u, raw)?
            } else if rx!(r"<form.*?>\s*Continue|cf-turnstile").is_match(&body) {
                return Err(Error::CaptchaRequired);
            } else {
                return Err(Error::Protocol);
            }
        };
        self.items
            .push(Entry::new(join(u, target.as_str())?).with_package(self.package.clone()));
        Ok(())
    }

    pub(super) fn prepare_redirects(&mut self) -> Result<bool, Error> {
        let path = self.root.path();
        if rx!(r"^/dl?/\d+/?$").is_match(path) {
            self.redirect_link(&self.root.clone())?;
            return Ok(true);
        }
        if let Some(raw) = fappic(path) {
            self.items.push(Entry::new(join(&self.root, &raw)?));
            return Ok(true);
        }
        let m = gallery(path).ok_or(Error::InvalidUrl)?;
        if &m[1] == "hqthumbs" {
            let url = join(
                &self.root,
                &format!("https://urlgalleries.net/en/{}/dummyGallery", &m[2]),
            )?;
            self.items.push(Entry::new(url));
            return Ok(true);
        }
        if &m[3] == "dummyGallery" || m.get(4).is_some() {
            return Ok(false);
        }
        let mut pairs: Vec<_> = self
            .root
            .query_pairs()
            .into_owned()
            .filter(|(k, _)| k != "a" && k != "p")
            .collect();
        pairs.extend([("a".into(), "10000".into()), ("p".into(), "1".into())]);
        self.root
            .set_path(&format!("{}/", path.trim_end_matches('/')));
        self.root.query_pairs_mut().clear().extend_pairs(pairs);
        Ok(false)
    }

    pub(super) fn redirect_gallery(&mut self, p: &Page) -> Result<(), Error> {
        let html = &p.body;
        let m = gallery(self.root.path()).ok_or(Error::Protocol)?;
        if &m[3] == "dummyGallery" {
            if is_container(&p.url) && p.url != self.root {
                self.add(p, p.url.as_str(), None, None, false);
            }
            return Ok(());
        }
        if m.get(4).is_some() {
            let raw = first(
                rx!(r#"(?:window\.location\.href|var\s+IMAGE_URL)\s*=\s*['"](https?://[^'"]+)"#),
                html,
            )
            .ok_or(Error::Protocol)?;
            self.add(p, raw, None, None, false);
            return Ok(());
        }
        let fallback = m[3].replace('-', " ");
        let title = first(rx!(r#"border=['"]0['"] /></a></div>(?:\s*<h\d+[^>]*>\s*)?([^<]+)(?:\s*</h\d+>\s*)?</td></tr><tr>"#), html)
            .or_else(|| first(rx!(r"<title>\s*([^<]+)</title>"), html))
            .map_or(fallback.as_str(), |s| s);
        self.title(&rx!(r"\s*[-|]\s*URLGalleries\s*$").replace_all(title, ""));
        self.title(&fallback);
        if self.page == 1
            && let Some(zip) = first(
                rx!(r#"class=['"]k2sZipLink['"]\s*href=['"]((?:https?|/)[^'"]+)"#),
                html,
            )
        {
            self.add(p, zip, None, None, true);
        }
        let before = self.items.len();
        for thumb in values(
            rx!(
                r#"class=['"](?:gallery|thumb)['"]\s*src=['"]((?:https?://[^/]*\.(?:imagevenue\.com|fappic\.com|imagetwist\.com))?/[^<>"']+)"#
            ),
            html,
        ) {
            if let Some(raw) = fappic(thumb) {
                self.add(p, &raw, None, None, false);
            } else if !thumb.starts_with('/') {
                self.add(p, thumb, None, None, false);
            }
        }
        let redirects: Vec<_> = values(rx!(r#"rel=['"]nofollow noopener['"] href=['"](/[^/'"]+)['"] target=['"]_blank"#), html)
            .chain(values(rx!(r#"href\s*=\s*['"](/[^'"]+)['"]\s*target\s*=\s*['"]_blank['"]\s*rel\s*=\s*['"]nofollow noopener"#), html))
            .collect();
        if redirects.len() > self.items.len() - before {
            for u in redirects {
                self.add(p, u, None, None, false);
            }
        }
        let next = format!("{}?p={}", p.url.path(), self.page + 1);
        if html.contains(&next) {
            self.schedule(join(&p.url, &next)?);
        }
        Ok(())
    }
}
