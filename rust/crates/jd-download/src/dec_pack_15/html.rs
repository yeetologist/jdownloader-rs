use super::{
    Crawler, Entry, Error, Page, Pattern, Result, Url, decode, extract_href_urls,
    extract_plaintext_urls, first, join, leaf, on_domain, required, rx, url, values,
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD},
};

fn unbase(s: &str) -> Result<String> {
    let data = percent_encoding::percent_decode_str(s).collect::<Vec<_>>();
    [STANDARD, URL_SAFE, STANDARD_NO_PAD, URL_SAFE_NO_PAD]
        .iter()
        .find_map(|e| e.decode(&data).ok())
        .and_then(|b| String::from_utf8(b).ok())
        .ok_or(Error::Protocol)
}
fn title(re: &Pattern, s: &str) -> Option<String> {
    first(re, s).map(|v| decode(v.trim()))
}

impl Crawler<'_> {
    pub(super) fn html(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        let s = &p.body;
        let pattern = match self.site {
            "ti1ca.com" => {
                if s.encode_utf16().count() < 500 {
                    return Err(Error::NotFound);
                }
                self.title = Some(decode(
                    u[url::Position::BeforePath..].trim_start_matches('/'),
                ));
                rx!(
                    r#"align=["']bottom["']>\s*<a href=["'](https?://(?:www\.)?ti1ca\.com/[a-z0-9]+-[^<>"']*?\.html)"#
                )
            }
            "tistory.com" => {
                self.title = title(rx!(r#"<title>[^"/]+ :: ([^<>"]+)</title>"#), s);
                rx!(r#"class=["']imageblock["'].*?<img src=["'](https?://[^<>"']+)"#)
            }
            "topdocumentaryfilms.com" => {
                self.title = title(rx!(r"<title>\s*([^<]+?)\s*- Top Documentary Films"), s);
                return self.add(required(
                    rx!(r#"itemprop=["']embedUrl["']\s*content=["']([^"']+)"#),
                    s,
                )?);
            }
            "two.re" => {
                return self.add(required(
                    rx!(r#"<a href=["'](https?://[^"']+)["'] class=["']download-link["']"#),
                    s,
                )?);
            }
            "topky.sk" => return self.topky(&p),
            "tvshows.club" => return self.shows(&p),
            "tv.adobe.com" => return self.adobe(&p),
            "tube.perverzija.com" => return self.tube(&p),
            "ub.uni-koeln.de" => return self.library(&p),
            "trinimixzone.com" => return self.forum(&p),
            _ => return Err(Error::Unsupported),
        };
        for link in values(pattern, s) {
            self.add(link)?;
        }
        if self.items.is_empty() {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    fn forum(&mut self, p: &Page) -> Result<()> {
        self.title = title(rx!(r"<title>(.*?)</title>"), &p.body);
        for link in extract_href_urls(&p.body, &p.url)
            .into_iter()
            .chain(extract_plaintext_urls(&p.body, None))
        {
            if !link.host_str().is_some_and(|h| on_domain(h, self.site)) {
                self.push(Entry::new(link));
            }
        }
        if p.body.contains("alerta_thx message")
            || p.body.contains("quick_password") && self.items.is_empty()
        {
            return Err(Error::AccountRequired);
        }
        Ok(())
    }

    fn tube(&mut self, p: &Page) -> Result<()> {
        let h = p.url.host_str().ok_or(Error::Protocol)?;
        for link in extract_href_urls(&p.body, &p.url)
            .into_iter()
            .chain(extract_plaintext_urls(&p.body, None))
        {
            if rx!(r"^https?://\w+\.xtremestream\.(?:co|xyz)/player/index\.php\?data=[a-f0-9]{32}$")
                .is_match(link.as_str())
            {
                self.push(Entry::new(link).with_referer(Some(p.url.clone())));
            }
        }
        if !self.items.is_empty() {
            let raw = title(
                rx!(r#"property\s*=\s*["']og:title["'] content\s*=\s*["']([^"']+)"#),
                &p.body,
            )
            .unwrap_or_else(|| leaf(&p.url).replace('-', " "));
            self.title = Some(
                raw.trim_start_matches("Watch FREE")
                    .trim_end_matches(h)
                    .trim()
                    .trim_end_matches('|')
                    .trim()
                    .to_owned(),
            );
            return Ok(());
        }
        for raw in values(rx!(r#"<iframe[^>]*src=["'](https?://[^"']+)"#), &p.body) {
            self.add(raw)?;
        }
        if self.items.is_empty() {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    fn topky(&mut self, p: &Page) -> Result<()> {
        let name = leaf(&p.url).replace('-', " ");
        self.title = Some(name.clone());
        let s = &p.body;
        for raw in values(rx!(r#"fo\.addVariable\("file",\s*"([^"]+)"\)"#), s) {
            self.add(raw)?;
        }
        for id in values(
            rx!(r#""https?://www\.youtube\.com/(?:v|embed)/([\w-]+)"#),
            s,
        ) {
            self.add(&format!("https://www.youtube.com/watch?v={id}"))?;
        }
        for re in [
            rx!(r#"data-instgrm-permalink="(https?://[^"]+)"#),
            rx!(r#""(https?://img\.[^/]+/spuntik/big/[^"]+)""#),
        ] {
            for raw in values(re, s) {
                self.add(raw)?;
            }
        }
        if let Some(raw) = first(rx!(r#"<source src="(https?://[^<>"]+)""#), s) {
            self.add(raw)?;
        }
        for raw in values(rx!(r"(https?://img\.topky\.sk/video/\d+/master\.m3u8)"), s) {
            self.add(raw)?;
        }
        if s.contains("box-audio-content") {
            let id = required(rx!(r"/(\d+)/[^/]+$"), p.url.path())?;
            self.push(
                Entry::new(url(&format!("https://img.topky.sk/audio/{id}.mp3"))?)
                    .with_name(Some(format!("{id}_{name}.mp3"))),
            );
        }
        if self.items.is_empty() {
            return Err(Error::Protocol);
        }
        Ok(())
    }

    fn shows(&mut self, p: &Page) -> Result<()> {
        let s = &p.body;
        let name=title(rx!(r"<title>(?:TV Show\s+)?([^<]+?)\s+(?:Today&#039;s TV Series|TV show. List of all seasons)"),s).unwrap_or_else(||p.url.path().split('/').nth(1).unwrap_or_default().replace('-'," "));
        self.title = Some(rx!(r" Download.?$").replace_all(&name, "").into_owned());
        for data in values(
            rx!(r#"<script defer src=["']data:text/javascript;base64,([a-z0-9_/+=%-]+)"#),
            s,
        ) {
            let Ok(script) = unbase(data) else { continue };
            for code in values(rx!(r#"arr\s*\[\s*"[^"]+"\s*\]\s*=\s*"([^"]+)""#), &script) {
                let mut raw = unbase(code)?;
                if raw.starts_with("aHR") {
                    raw = unbase(&raw)?;
                }
                self.add(&raw)?;
            }
            if !self.items.is_empty() {
                break;
            }
        }
        for raw in values(
            rx!(
                r#"<div[^>]+itemprop\s*=\s*"containsSeason"[^>]*>\s*<div[^>]+class\s*=\s*"card"[^>]*>\s*<a[^>]+href\s*=\s*"([^"]+)""#
            ),
            s,
        ) {
            self.push(Entry::new(join(&p.url, raw)?));
        }
        if self.items.is_empty() {
            return Err(Error::Protocol);
        }
        Ok(())
    }

    fn library(&mut self, p: &Page) -> Result<()> {
        let rights =
            first(rx!(r#"id="metadata_object_rechte">\s*(.*?)\s*</"#), &p.body).unwrap_or_default();
        if !rights.eq_ignore_ascii_case("Kein Urheberrechtsschutz")
            && !rx!(r"freier Zugang").is_match(rights)
        {
            return Err(Error::Restricted);
        }
        self.title = title(rx!(r#"id="metadata_object_title">\s*(.*?)\s*</"#), &p.body);
        let pages = rx!(
            r#"<a class="co-page-link[^"]*" id="pageTitle-\d+"[^>]*item_id="(\d+)" item_file="([^"]+)"\s*>"#
        );
        let width = pages.find_iter(&p.body).count().to_string().len().min(8);
        let collection = required(rx!(r"collection/(.+)"), p.url.path())?;
        for (i, c) in pages
            .captures_iter(&p.body)
            .take(self.options.max_items)
            .enumerate()
        {
            let (_, [id, file]) = c.extract();
            let link = url(&format!(
                "http://www.ub.uni-koeln.de/utils/getdownloaditem/collection/{collection}/type/compoundobject/show/{id}/cpdtype/monograph/filename/{file}"
            ))?;
            self.push(Entry::new(link).with_name(Some(format!("Seite_{:0width$}.jpg", i + 1))));
        }
        Ok(())
    }
}
