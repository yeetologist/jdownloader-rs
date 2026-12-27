use super::{
    Crawler, Entry, Error, HashSet, HeaderMap, HeaderValue, Result, Url, decode, decoded,
    extension, first, header, is_container, join, leaf, links, og, on_domain, parse_http_url,
    query, referer_headers, required, routes, rx, site_host, url, values,
};

fn password(s: &str) -> Option<String> {
    first(
        rx!(r"<strong>Passwort?:?\s*</strong></td>.*?<td\s*>\s*(.*?)\s*</td>"),
        s,
    )
    .filter(|v| !v.eq_ignore_ascii_case("no password"))
    .map(decode)
}
fn sr_title(s: &str) -> Option<String> {
    let raw = [
        rx!(r#"<h1 itemprop="name">(.*?)</h1>"#),
        rx!(r"<h1><a href[^>]+>(.*?)</a></h1>"),
        rx!(r"<title>(.*?)</title>"),
        rx!(r"<b>Download Fast:(.*?)</b>"),
        rx!(r##"color="#ffffff" size="1">(.*?)free from rapidshare"##),
    ]
    .iter()
    .find_map(|re| first(re, s))?;
    let s = decode(raw)
        .replace("VA - ", "")
        .replace("Various Artists - ", "")
        .replace('–', "-")
        .replace(':', ",")
        .replace(['/', '\\'], "&")
        .replace('’', "'")
        .replace('[', "(")
        .replace(']', ")");
    let s =
        rx!(r"\b(?:mp3|ape|flac|lossless?|alac|vinyl|hdtracks|box set|\d+\s*(?:kbps|albums|cd))\b")
            .replace_all(&s, "");
    let s = rx!(r"\(\s*\)|320$").replace_all(&s, "");
    let mut upper = true;
    let mut name = String::new();
    for c in s.split_whitespace().collect::<Vec<_>>().join(" ").chars() {
        if upper {
            name.extend(c.to_uppercase());
        } else {
            name.push(c);
        }
        upper = " -.(\"".contains(c);
    }
    Some(name.trim_end_matches(['&', '+', ',', ' ']).to_owned())
}
fn sr_ignore(v: &Url) -> bool {
    rx!(r"\?media=|/uploads/img/|_04c\.png$|_kap-download\.jpg$|_download-button\.png$|_download\.png$|1418317446_53af83b0c0ff48717413b401bdc95723|qm9ccs3xn4c9le2paels|discogs|tracklist|all-music|junodownload|signup\?|://(?:www\.)?(?:ax-d\.pixfuture\.net|friendlyduckaffiliates\.com|facebook|twitter\.com|x\.com|plus\.google\.com)").is_match(v.as_str())
}
impl Crawler<'_> {
    pub(super) fn srbox(&mut self, u: &Url) -> Result<()> {
        if u.path().starts_with("/go/") {
            let p = self.request(u, &referer_headers(&url("https://isrbx.me/")?), None, false)?;
            let v = p
                .location
                .filter(|v| v.host_str() != u.host_str())
                .ok_or(Error::NotFound)?;
            self.push(Entry::new(v));
            return Ok(());
        }
        let p = self.get(u)?;
        if p.url.path() == "/"
            || rx!(r"An error has occurred|The article cannot be found").is_match(&p.body)
        {
            return Err(Error::NotFound);
        }
        self.title = sr_title(&p.body);
        for raw in values(rx!(r#"<a href=["'](https?://[^'"]+)"#), &p.body) {
            let Some(v) = parse_http_url(raw, None) else {
                continue;
            };
            if sr_ignore(&v) {
                continue;
            }
            if v.host_str().is_some_and(routes::sr_host) {
                if let Some(data) = first(rx!(r"url=(aHR0c[^?]+)"), v.as_str()) {
                    self.add(&decoded(data)?)?;
                } else if v.path().starts_with("/go/") || v.path().ends_with("/go.php") {
                    self.push(Entry::new(v));
                }
            } else {
                self.push(Entry::new(v));
            }
        }
        for raw in values(rx!(r#"(https?://[^/"' ]+/go/[a-f0-9]+)"#), &p.body) {
            self.add(raw)?;
        }
        let mut images = Vec::new();
        for raw in values(rx!(r#"<img src="(https?://[^"]+/uploads/[^"]+)""#), &p.body) {
            let v = url(raw)?;
            if sr_ignore(&v)
                || raw.contains("foto")
                || !v
                    .host_str()
                    .is_some_and(|h| routes::sr_host(h) || on_domain(h, "lectro.ws"))
            {
                continue;
            }
            images.push(v);
            let full = raw.replace("/thumbs/", "/").replace("/medium/", "/");
            if raw != full {
                images.push(url(&full)?);
            }
        }
        let multiple = images.len() > 1;
        for (i, v) in images.into_iter().enumerate() {
            let name = self.title.as_ref().map(|s| {
                let album = rx!(r"\s*\(\d{4}\)$").replace_all(s, "");
                let index = if multiple {
                    format!("_{}", i + 1)
                } else {
                    String::new()
                };
                format!("{album}{index}.{}", extension(&v))
            });
            self.push(Entry::new(v).with_name(name));
        }
        Ok(())
    }
    pub(super) fn snurl(&mut self, u: &Url) -> Result<()> {
        let mut p = self.request(u, &HeaderMap::new(), None, false)?;
        if let Some(v) = p.location.take() {
            if !self.allowed(v.host_str().unwrap_or_default()) || !is_container(&v) {
                self.push(Entry::new(v));
                return Ok(());
            }
            p = self.request(&v, &HeaderMap::new(), None, false)?;
        }
        if rx!(r"An error has occurred:").is_match(&p.body) {
            return Err(Error::NotFound);
        }
        if p.body.contains("Please enter a passcode to continue to") {
            let pass = self
                .options
                .password
                .as_deref()
                .ok_or(Error::PasswordRequired)?;
            let form = required(
                rx!(r#"(<form\b[^>]*name=["']pkeyform["'].*?</form>)"#),
                &p.body,
            )?;
            let action = first(rx!(r#"action=["']([^"']+)"#), form)
                .map_or_else(|| Ok(p.url.clone()), |a| join(&p.url, a))?;
            if action.origin() != p.url.origin() {
                return Err(Error::Restricted);
            }
            let mut body = url::form_urlencoded::Serializer::new(String::new());
            for input in values(rx!(r"(<input\b[^>]*>)"), form) {
                if let Some(key) = first(rx!(r#"name=["']([^"']+)"#), input)
                    && key != "pkey"
                    && input.contains("hidden")
                {
                    body.append_pair(
                        key,
                        &decode(first(rx!(r#"value=["']([^"']*)"#), input).unwrap_or_default()),
                    );
                }
            }
            body.append_pair("pkey", pass);
            p = self.request(
                &action,
                &referer_headers(&p.url),
                Some(body.finish()),
                false,
            )?;
            if p.location.is_none() {
                return Err(Error::PasswordRequired);
            }
        }
        self.push(Entry::new(p.location.ok_or(Error::NotFound)?));
        Ok(())
    }
    pub(super) fn redirect_link(&mut self, u: &Url) -> Result<()> {
        let p = self.request(u, &HeaderMap::new(), None, self.site == "swrmediathek.de")?;
        if let Some(e) = p.direct {
            self.push(e);
            return Ok(());
        }
        let v = p.location.ok_or(Error::NotFound)?;
        let h = v.host_str().unwrap_or_default();
        let xfs =
            rx!(r"^/(?:d/[a-z0-9]+|e/[a-z0-9]{12}|embed-[a-z0-9]{12}\.html|[a-z0-9]{12}(?:/.+)?)$");
        match self.site {
            "terabytez.org"
                if !matches!(h, "terabytez.org" | "www.terabytez.org")
                    || !xfs.is_match(v.path()) =>
            {
                return Err(Error::NotFound);
            }
            "swrmediathek.de"
                if !rx!(r"^(?:\w+\.)?ardmediathek\.de$").is_match(h) || v.as_str().len() < 40 =>
            {
                return Err(Error::NotFound);
            }
            _ => {}
        }
        self.push(Entry::new(v));
        Ok(())
    }
    pub(super) fn szort(&mut self, u: &Url) -> Result<()> {
        if u.as_str().contains(".php") || rx!(r"\.gif$").is_match(u.as_str()) {
            return Err(Error::Empty);
        }
        let p = self.request(u, &HeaderMap::new(), None, true)?;
        if p.body.contains("error-404 text-center") {
            return Err(Error::NotFound);
        }
        if let Some(v) = p.location {
            self.push(Entry::new(v));
            return Ok(());
        }
        let raw = required(
            rx!(r#"(?:<frame name="strona" src|window\.location\.href)="([^"]+)"#),
            &p.body,
        )?;
        self.push(Entry::new(join(&p.url, raw)?));
        Ok(())
    }
    pub(super) fn sexuria(&mut self, u: &Url) -> Result<()> {
        if let Some(id) = query(u, "id") {
            return self.add(&format!(
                "https://sexuria.com/Pornos_Kostenlos_liebe_{id}.html"
            ));
        }
        if let Some(id) = first(rx!(r"dl_links_\d+_(\d+)\.html"), u.path()) {
            let info = self.get(&url(&format!(
                "https://sexuria.com/v1/Pornos_Kostenlos_info_{id}.html"
            ))?)?;
            let pw = password(&info.body);
            let p = self.get(u)?;
            for raw in values(
                rx!(r#"value="(https?://[^/]+/out\.php\?id=\d+&part=\d+&link=\d+)" readonly"#),
                &p.body,
            )
            .take(self.options.max_pages)
            {
                if self.full() {
                    break;
                }
                let v = url(&raw.replace("http://sexuria.com/", "https://www.sexuria.com/"))?;
                let target = self
                    .request(&v, &referer_headers(&p.url), None, false)?
                    .location
                    .filter(|t| !t.host_str().is_some_and(|h| on_domain(h, "sexuria.com")))
                    .ok_or(Error::NotFound)?;
                self.push(Entry::new(target).with_password(pw.clone()));
            }
            return Ok(());
        }
        let p = self.get(u)?;
        if !p.body.contains("melden.php") {
            return Err(Error::NotFound);
        }
        self.title = first(rx!(r"^/(?:Pornos_Kostenlos_)?(.+)\.html$"), p.url.path()).map(decode);
        let pw = password(&p.body);
        for raw in values(
            rx!(r#"onclick="this\.className\+=' disabled'" href="(https?[^"]+)"#),
            &p.body,
        ) {
            self.push(Entry::new(url(raw)?).with_password(pw.clone()));
        }
        if self.items.is_empty() {
            for raw in values(rx!(r#""(dl_links_\d+_\d+\.html)""#), &p.body) {
                self.push(
                    Entry::new(url(&format!("http://sexuria.to/v1/{raw}"))?)
                        .with_password(pw.clone()),
                );
            }
        }
        Ok(())
    }
    pub(super) fn taiwebs(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        for v in links(&p.body, &p.url).filter(|v| site_host(v) == Some("br0wsers.com")) {
            self.push(Entry::new(v));
        }
        Ok(())
    }
    fn mirror(&mut self, v: Url) -> Result<Entry> {
        if let Some(id) = first(rx!(r"/dl/goo/[^/]+/([a-z0-9_/+=%-]+)"), v.path()) {
            return Ok(Entry::new(url(&format!(
                "https://drive.google.com/file/d/{}",
                decoded(id)?
            ))?));
        }
        if let Some(raw) = first(rx!(r"/dlfast/[^/]+/(aHR0[a-z0-9_/+=%-]+)"), v.path()) {
            return Ok(Entry::new(url(&decoded(raw)?)?));
        }
        if !v.host_str().is_some_and(|h| self.allowed(h)) {
            return Ok(Entry::new(v));
        }
        let p = self.request(&v, &HeaderMap::new(), None, false)?;
        p.direct
            .or_else(|| p.location.map(Entry::new))
            .ok_or(Error::Protocol)
    }
    pub(super) fn browsers(&mut self, u: &Url) -> Result<()> {
        let mut parts = leaf(u).trim_end_matches(".html").rsplitn(3, '-');
        let ils = parts.next().ok_or(Error::InvalidUrl)?;
        let tlv = parts.next().ok_or(Error::InvalidUrl)?;
        let mut h = referer_headers(u);
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://br0wsers.com"),
        );
        h.insert(
            "x-requested-with",
            HeaderValue::from_static("XMLHttpRequest"),
        );
        let s = self
            .request(
                &url("https://br0wsers.com/data.php")?,
                &h,
                Some(format!("ils={ils}&tlv={tlv}&actions=bannersxyz")),
                true,
            )?
            .body;
        let re = rx!(r#"id="various1" href="(https?://[^"]+)""#);
        let mirrors = re.is_match(&s);
        let re = if mirrors {
            re
        } else {
            rx!(r#"<a href="(https?://[^"]+)"[^>]*onclick="myfunctions_"#)
        };
        let urls: Vec<_> = values(re, &s).collect();
        if urls.len() > 1 {
            self.title = if let Some(name) = first(rx!(r#"&ref=([^&?"']+)"#), &s) {
                Some(decoded(name)?)
            } else {
                og(&self.get(u)?.body)
                    .map(|s| s.replace(" | Br0wsers.com", ""))
                    .or_else(|| parts.next().map(str::to_owned))
            };
        }
        let mut seen = HashSet::new();
        for raw in urls {
            if self.full() {
                break;
            }
            if !seen.insert(raw) {
                continue;
            }
            if mirrors {
                match self.mirror(url(raw)?) {
                    Ok(entry) => self.push(entry.with_password(Some("taiwebs.com".to_owned()))),
                    Err(Error::NotFound) => {}
                    Err(e) => return Err(e),
                }
            } else {
                self.add(raw)?;
            }
        }
        if !seen.is_empty() && self.items.is_empty() {
            return Err(Error::NotFound);
        }
        Ok(())
    }
}
