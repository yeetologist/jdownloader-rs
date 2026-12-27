use super::{
    Crawler, Entry, Error, HashSet, HeaderMap, Page, Result, Url, decode, extract_href_urls,
    extract_plaintext_urls, first, join, json, leaf, number, required, rows, rx, url_name, values,
};
use crate::hostweb::text::size;

fn vid(u: &Url) -> Option<String> {
    u.query_pairs()
        .find(|(k, _)| k == "vid")
        .map(|(_, v)| v.into_owned())
}
fn mo(b: &str) -> Option<u64> {
    size(first(rx!(r"(\d+ Mo)"), b)?, Some(true))
}

impl Crawler<'_> {
    pub(super) fn otaku(&mut self, u: &Url) -> Result<()> {
        if rx!(r"^/launch-download-[12]-\d+-ddl-\d+\.html$").is_match(u.path()) {
            self.push(Entry::new(u.clone()));
            return Ok(());
        }
        let p = self.request(u, &HeaderMap::new(), None, true)?;
        if let Some(link) = p.location {
            if link != p.url {
                return Err(Error::Unsupported);
            }
            self.push(Entry::new(link));
            return Ok(());
        }
        if u.host_str() == Some("forum.otaku-attitude.net") {
            return self.forum(&p);
        }
        let b = &p.body;
        let id = first(rx!(r#"class="fiche_id"[^>]*>(\d+)</span>"#), b).ok_or(Error::NotFound)?;
        let name = first(rx!(r#"<h1 itemprop="name">([^<]+)<a"#), b).map_or_else(
            || leaf(&p.url).trim_end_matches(".html").replace('-', " "),
            |s| decode(s.trim()),
        );
        self.title = Some(name.clone());
        let ids: Vec<_> =
            values(rx!(r#"class="download(?: cell_impaire)?" id="(\d+)""#), b).collect();
        if ids.is_empty() {
            return Err(Error::NotFound);
        }
        let mut base = None;
        let direct = |n: &str| join(&p.url, &format!("/launch-download-1-{id}-ddl-{n}.html"));
        for row in values(
            rx!(r#"(<tr class="download cell_impaire bonus".*?</tr>)"#),
            b,
        ) {
            let n = required(rx!(r#"id="(\d+)""#), row)?;
            let file = first(rx!(r#"class="cell cell_bonus"[^>]*>([^<]+)</td>"#), row).map(decode);
            if base.is_none() {
                base = file
                    .as_deref()
                    .and_then(|f| f.split_once('_'))
                    .map(|(s, _)| s.to_owned());
            }
            self.push(Entry::new(direct(n)?).with_name(file).with_size(mo(row)));
        }
        let sizes: std::collections::HashMap<_, _> =
            values(rx!(r"(<strong>\d+</strong>.*?</tr>)"), b)
                .filter_map(|r| Some((first(rx!(r"<strong>(\d+)"), r)?, mo(r)?)))
                .collect();
        let res: Vec<_> = values(rx!(r#"class="cell">(\d+×\d+)px</td>"#), b).collect();
        let width = ids.len().to_string().len();
        for (i, n) in ids.iter().enumerate() {
            let number = format!("{:0width$}", n.parse::<u64>().map_err(|_| Error::Protocol)?);
            let hd = if res.len() == ids.len() && res[i].contains("720") {
                "_[HD]"
            } else {
                ""
            };
            let file = base.as_ref().map_or_else(
                || format!("{name}_{number}.mp4"),
                |s| format!("{s}_{name}_-_{number}{hd}.mp4"),
            );
            self.push(
                Entry::new(direct(n)?)
                    .with_name(Some(file))
                    .with_size(sizes.get(number.as_str()).copied()),
            );
        }
        Ok(())
    }
    fn forum(&mut self, p: &Page) -> Result<()> {
        self.title = Some(required(rx!(r"/video/view/([^/]+)"), p.url.path())?.replace('-', " "));
        self.videos(p);
        let mut current = vid(&p.url);
        let mut seen = HashSet::new();
        let mut pages = 1;
        for link in extract_href_urls(&p.body, &p.url) {
            if self.full() || pages >= self.options.max_pages {
                break;
            }
            if link.origin() != p.url.origin() || link.path() != p.url.path() {
                continue;
            }
            let Some(id) = vid(&link) else {
                continue;
            };
            if current.is_none() {
                current = Some(id);
                continue;
            }
            if Some(&id) == current.as_ref() || !seen.insert(id) {
                continue;
            }
            let part = self.get(&link)?;
            self.videos(&part);
            pages += 1;
        }
        Ok(())
    }
    fn videos(&mut self, p: &Page) {
        for link in extract_href_urls(&p.body, &p.url)
            .into_iter()
            .chain(extract_plaintext_urls(&p.body, None))
        {
            if leaf(&link).to_ascii_lowercase().ends_with(".mp4") {
                let name = url_name(leaf(&link));
                self.push(Entry::new(link).with_name(name));
            }
        }
    }
    pub(super) fn tv(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        if p.body.contains("Video ist nicht mehr verfügbar")
            || p.body.contains("Video nicht mehr verfügbar")
        {
            return Err(Error::NotFound);
        }
        let Some(data) = first(
            rx!(r#"(?:var contentResources?\s*=|"contentResources?"\s*:)\s*(\[.*?\])"#),
            &p.body,
        ) else {
            return Err(Error::Empty);
        };
        if !p.body.contains("og:published_time") {
            return Err(Error::Empty);
        }
        if rows(&json(data)?).any(|v| {
            number(&v["id"]).is_some() && v["contentType"].is_string() && v["title"].is_string()
        }) {
            return Err(Error::Unsupported);
        }
        Err(Error::Empty)
    }
}
