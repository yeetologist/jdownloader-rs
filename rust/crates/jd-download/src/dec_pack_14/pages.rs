use super::{
    Crawler, Entry, Error, HashSet, HeaderMap, HeaderValue, Result, Url, decode, decoded,
    extension, extract_href_urls, field, first, header, is_container, join, json, leaf, links, og,
    parse_http_url, query, referer_headers, required, rows, rx, site_host, size, url, url_name,
    values,
};

fn song(id: &str) -> Result<Url> {
    if !rx!(r"^\d+$").is_match(id) {
        return Err(Error::InvalidUrl);
    }
    url(&format!(
        "https://www.soundclick.com/music/songInfo.cfm?songID={id}"
    ))
}
fn xhr() -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    h
}
impl Crawler<'_> {
    pub(super) fn solar(&mut self, u: &Url) -> Result<()> {
        let p = self.get(&url(&format!("{u}/watching"))?)?;
        self.title = Some(
            first(
                rx!(
                    r#"name=["']description["']\s+content=["']Watch (.*?) Online\s*(?:For)?\s*Free"#
                ),
                &p.body,
            )
            .map_or_else(|| p.url.path().to_owned(), decode),
        );
        for raw in values(rx!(r#"<a\b[^>]*data-file=["']([^"']+)"#), &p.body).chain(first(
            rx!(r#"id\s*=\s*["']iframe-embed["']\s*src\s*=\s*["']([^"']+)"#),
            &p.body,
        )) {
            self.push(Entry::new(join(&p.url, raw)?));
        }
        Ok(())
    }
    pub(super) fn soundsnap(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        if !is_container(&p.url)
            || rx!(r"Page not found|Sorry, unable to find that page").is_match(&p.body)
        {
            return Err(Error::NotFound);
        }
        let re = rx!(r"node[-/](\d+)");
        let re = if re.is_match(&p.body) {
            re
        } else {
            rx!(r#""nid"\s*:\s*"?(\d+)"#)
        };
        for id in values(re, &p.body) {
            self.add(&format!("https://www.soundsnap.com/node/{id}"))?;
        }
        Ok(())
    }
    pub(super) fn soundclick(&mut self, u: &Url) -> Result<()> {
        if let Some(id) = query(u, "ID").or_else(|| query(u, "songID")) {
            self.push(Entry::new(song(&id)?));
            return Ok(());
        }
        let s = self.get(u)?.body;
        let artist = first(
            rx!(r#"id=["']sclkArtist_pageHead_name["'][^>]*>([^<]+)"#),
            &s,
        )
        .map(decode)
        .or_else(|| og(&s));
        self.title = artist.clone().or_else(|| query(u, "bandID"));
        let re = rx!(r#"data-songid=["'](\d+)"#);
        let re = if re.is_match(&s) {
            re
        } else {
            rx!(r"songid=(\d+)")
        };
        if !re.is_match(&s) {
            return Err(Error::NotFound);
        }
        for id in values(re, &s) {
            let name = artist
                .as_ref()
                .map_or_else(|| format!("{id}.mp3"), |a| format!("{a} - {id}.mp3"));
            self.push(Entry::new(song(id)?).with_name(Some(name)));
        }
        Ok(())
    }
    pub(super) fn stay(&mut self, u: &Url) -> Result<()> {
        let h = xhr();
        let p = self.request(
            &url("https://stayonline.pro/ajax/linkView.php")?,
            &h,
            Some(format!("id={}&ref=", leaf(u))),
            false,
        )?;
        let data = json(&p.body)?;
        if data["status"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case("error"))
        {
            return Err(Error::NotFound);
        }
        self.add(field(&data["value"])?)
    }
    pub(super) fn storj(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        let path =
            percent_encoding::percent_decode_str(required(rx!(r"^/s/[^/]+/(.+)"), u.path())?)
                .decode_utf8_lossy();
        if p.body.contains("download=1") {
            let mut direct = p.url;
            direct.set_query(Some("download=1"));
            let len = first(rx!(r#"class=["']mt-3["'][^>]*>([^<]+)"#), &p.body)
                .and_then(|v| size(v, None));
            self.push(
                Entry::new(direct)
                    .with_name(url_name(leaf(u)))
                    .with_subdir(path.rsplit_once('/').map(|(d, _)| d.to_owned()))
                    .with_size(len),
            );
            return Ok(());
        }
        self.title = Some(path.into_owned());
        for block in values(
            rx!(r#"(<a\b[^>]*class=["']directory-link["'].*?</a>)"#),
            &p.body,
        ) {
            let (Some(mut v), Some(name), Some(raw)) = (
                extract_href_urls(block, &p.url).into_iter().next(),
                first(rx!(r#"class=["']directory-name["'][^>]*>([^<]+)"#), block),
                first(rx!(r#"class=["']directory-size["'][^>]*>([^<]+)"#), block),
            ) else {
                continue;
            };
            v.set_query(Some("download=1"));
            v.set_fragment(None);
            self.push(
                Entry::new(v)
                    .with_name(Some(decode(name)))
                    .with_size(size(raw, None).filter(|n| *n > 0)),
            );
        }
        Ok(())
    }
    pub(super) fn subsource(&mut self, u: &Url) -> Result<()> {
        let slug = leaf(u);
        let mut h = referer_headers(&url("https://subsource.net/")?);
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://subsource.net"),
        );
        let p = self.request(
            &url(&format!("https://api.subsource.net/v1/subtitles/{slug}"))?,
            &h,
            None,
            true,
        )?;
        let data = json(&p.body)?;
        self.title = Some(field(&data["movie"]["title"])?.to_owned());
        let mut ids = HashSet::new();
        for sub in rows(&data["subtitles"]) {
            let id = &sub["id"];
            if id.is_null() {
                continue;
            }
            let id = id.as_str().map_or_else(|| id.to_string(), str::to_owned);
            if !ids.insert(id.clone()) {
                continue;
            }
            let link = field(&sub["link"])?;
            let v = if link.starts_with("https://") {
                url(link)?
            } else {
                url(&format!(
                    "https://subsource.net/subtitle/{}",
                    link.trim_start_matches('/')
                ))?
            };
            self.push(Entry::new(v).with_name(Some(format!(
                "{slug}_{}_{id}.zip",
                field(&sub["language"])?
            ))));
        }
        Ok(())
    }
    pub(super) fn albums(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        if p.body.contains("album-join-message") {
            return Err(Error::AccountRequired);
        }
        if u.path().contains("/album/") {
            let user = required(rx!(r"^/[^/]+/([^/]+)/"), u.path())?;
            let name =
                first(rx!(r#"<h2 class=["']title["']>([^<]+)"#), &p.body).unwrap_or(p.url.as_str());
            let title = format!("{user} - {}", decode(name).trim());
            let images: Vec<_> = values(
                rx!(r#"<li class=["']photo-container["'][^>]*>\s*<a href=["'](https?://[^"']+)"#),
                &p.body,
            )
            .collect();
            let width = images.len().to_string().len();
            for (i, raw) in images.into_iter().enumerate() {
                let v = url(raw)?;
                let name = format!("{:0width$}_{title}.{}", i + 1, extension(&v));
                self.push(Entry::new(v).with_name(Some(name)));
            }
            self.title = Some(title);
        } else {
            for page in 0..self.options.max_pages {
                let offset = self.items.len();
                let s = if page == 0 {
                    self.get(&join(u, "photos/view/photosets/")?)?.body
                } else {
                    self.request(
                        &join(u, &format!("photos/?partial=true&offset={offset}"))?,
                        &xhr(),
                        None,
                        true,
                    )?
                    .body
                };
                for raw in values(
                    rx!(r#"["'](/(?:girls|members)/[\w-]+/album/\d+/[\w-]+/)"#),
                    &s,
                ) {
                    self.add(&format!("https://www.suicidegirls.com{raw}"))?;
                }
                if self.full() || self.items.len() - offset < 9 {
                    break;
                }
            }
        }
        if self.items.is_empty() {
            return Err(Error::AccountRequired);
        }
        Ok(())
    }
    pub(super) fn sweet(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        self.title = Some(required(rx!(r"^/([^/]+)"), u.path())?.replace('-', " "));
        for image in values(
            rx!(
                r#"href\s*=\s*["'][^"']*goto[^"']*["'][^>]*>\s*<img\s*src\s*=\s*["'](https?://[^"']+)"#
            ),
            &p.body,
        ) {
            self.add(image)?;
        }
        let mut seen = HashSet::new();
        for id in values(rx!(r#"get_download_link\(['"]([^'"]+)"#), &p.body)
            .filter(|s| seen.insert(*s))
            .take(self.options.max_pages)
        {
            if self.full() {
                return Ok(());
            }
            let body = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("id", id)
                .finish();
            let data = json(
                &self
                    .request(
                        &join(&p.url, "/get_file.php")?,
                        &referer_headers(&p.url),
                        Some(body),
                        true,
                    )?
                    .body,
            )?;
            if let Some(raw) = first(rx!(r#"<a href=["']([^"']+)"#), field(&data["htmlcode"])?) {
                self.add(raw)?;
            }
        }
        for raw in values(rx!(r"/goto\?([a-z0-9_/+=%-]+)"), &p.body) {
            if !seen.insert(raw) {
                continue;
            }
            let encoded: String = raw
                .chars()
                .enumerate()
                .skip(1)
                .filter(|(i, _)| *i == 1 || !(raw.len() - i).is_multiple_of(3))
                .map(|(_, c)| c)
                .collect();
            self.add(&decoded(&encoded)?)?;
        }
        Ok(())
    }
    pub(super) fn sxr(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        self.title = Some(required(rx!(r"^\d+-(.+)\.html$"), leaf(u))?.replace('-', " "));
        let pw = first(
            rx!(r"Password file\s*</strong></td>\s*<td>([^<]+)"),
            &p.body,
        )
        .map(|s| decode(s.trim()));
        let mut candidates = Vec::new();
        for re in [
            rx!(r#"target="_blank" href="(https?://[^"]+)" class="btn vertab""#),
            rx!(r#"target="_blank" href="(https?://[^"]+)"[^>]*>\d+"#),
        ] {
            candidates.extend(values(re, &p.body).filter_map(|s| parse_http_url(s, None)));
            if !candidates.is_empty() {
                break;
            }
        }
        if candidates.is_empty() {
            candidates.extend(links(&p.body, &p.url));
        }
        for v in candidates {
            if !matches!(site_host(&v), Some("sexuria.net" | "sexuria.org")) {
                self.push(Entry::new(v).with_password(pw.clone()));
            }
        }
        Ok(())
    }
}
