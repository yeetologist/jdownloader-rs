use super::{
    Crawler, Entry, Error, Result, Url, b64, decode, field, first, join, json, leaf, list, number,
    required, rx, url, values,
};
impl Crawler<'_> {
    pub(super) fn page(&mut self, u: &Url) -> Result<()> {
        let p = if self.site == "pless.pl" {
            self.get(&join(u, &format!("{}/?p=lista", u.path()))?)?
        } else {
            self.get(u)?
        };
        let s = p.body.as_str();
        match self.site {
            "veoh.com" => self.add(
                first(
                    rx!(r#"<param name="movie" value="(https?://(?:www\.)?youtube\.com/v/[^"]+)"#),
                    s,
                )
                .ok_or(Error::Unsupported)?,
            )?,
            "videacesky.cz" => {
                if s.contains("Toto video je dočasně nedostupné") {
                    return Err(Error::NotFound);
                }
                if let Some(v) = first(
                    rx!(r#"og:video["'][^>]*content=["']([^"']*youtube\.com[^"']*)"#),
                    s,
                ) {
                    return self.add(v);
                }
                self.add(required(rx!(r"file:\s*'(https?://[^']+)'"), s)?)?;
                self.title = first(rx!(r"title:\s*'(.*?)'"), s).map(decode);
                if let Some(raw) = first(rx!(r#"file:\s*"([^"]+)""#), s) {
                    let name = self
                        .title
                        .as_ref()
                        .zip(first(rx!(r#"label:\s*"([^"]+)""#), s))
                        .map(|(t, l)| format!("{t}.{l}.srt"));
                    self.push(Entry::new(join(&p.url, raw)?).with_name(name));
                }
            }
            "videofloppy.com" => self.add(
                &required(rx!(r#"src=["'](https?://[^"']+)["'][^>]*>\s*</iframe>"#), s)?
                    .replace("/e//", "/e/"),
            )?,
            "vipergirls.to" => {
                return Err(
                    if s.contains("Generate fresh links by refreshing the source page") {
                        Error::NotFound
                    } else {
                        Error::CaptchaRequired
                    },
                );
            }
            "vimm.net" => self.vimm(u, s)?,
            "viz.com" => self.viz(u, s)?,
            "volafile.org" => self.room(s)?,
            "pless.pl" => {
                self.title = Some(
                    first(rx!(r"<title>(.*?)</title>"), s)
                        .map_or_else(|| p.url.path().to_owned(), |t| decode(t.trim())),
                );
                for v in values(
                    rx!(r#"data-url=["'](https?://gal\.pless\.pl/[^"']+\.jpe?g[^"']*)"#),
                    s,
                ) {
                    self.add(v)?;
                }
            }
            "wcoforever.tv" => {
                if s.contains("This Video Is for Premium Users") {
                    return Err(Error::AccountRequired);
                }
                let pattern =
                    rx!(r"<title>(?:Watch\s+)?([^<]+?)\s*(?:Online\s+-|\w+\s+[ds]ubbed\s*(?:-|<))");
                self.title = Some(
                    first(pattern, s).map_or_else(|| p.url.path().to_owned(), |t| decode(t.trim())),
                );
                let embeds =
                    rx!(r#"<iframe[^>]+src\s*=\s*["'](https?://embed\.wcostream\.com/[^"']+)"#);
                let fallback = rx!(r#"Is the video too slow[^<]+<a[^>]+href\s*=\s*["']([^"']+)"#);
                for re in [
                    rx!(
                        r#"<div[^>]*class\s*=\s*"[^"]*cat-eps[^"]*"[^>]*>\s*<a[^>]*href\s*=\s*"([^"]+)""#
                    ),
                    if embeds.is_match(s) { embeds } else { fallback },
                ] {
                    for v in values(re, s) {
                        self.push(Entry::new(join(&p.url, v)?));
                    }
                }
            }
            _ => return Err(Error::Unsupported),
        }
        Ok(())
    }
    fn vimm(&mut self, u: &Url, s: &str) -> Result<()> {
        if s.contains("unavailable at the request of") {
            return Err(Error::NotFound);
        }
        let data = json(required(
            rx!(r"(?:var|const|let)\s+(?:allMedia|media)\s*=\s*(\[.*?\]);"),
            s,
        )?)?;
        let rows = list(&data)?;
        let formats =
            first(rx!(r#"<select[^>]*id="dl_format"[^>]*>(.*?)</select>"#), s).unwrap_or_default();
        let alt = values(rx!(r#"<option[^>]*value="(\d+)""#), formats).nth(1);
        for row in rows {
            let id = number(&row["ID"])?;
            let name = b64(field(&row["GoodTitle"])?)?;
            let mut link = u.clone();
            let kib = |k: &str| number(&row[k]).ok()?.checked_mul(1024).filter(|n| *n > 0);
            if rows.len() == 1
                && let Some(format) = alt
                && number(&row["AltZipped"]).is_ok()
            {
                link.set_fragment(Some(&format!("?media_id={id}&format_id={format}")));
                self.push(
                    Entry::new(link.clone())
                        .with_name(Some(name.clone()))
                        .with_size(kib("AltZipped")),
                );
            }
            link.set_fragment(Some(&format!("?media_id={id}")));
            self.push(
                Entry::new(link)
                    .with_name(Some(name))
                    .with_size(kib("Zipped")),
            );
            if self.full() {
                break;
            }
        }
        if self.items.len() > 1 {
            self.title = self.items.last().and_then(|e| e.name.clone());
        }
        Ok(())
    }
    fn viz(&mut self, u: &Url, s: &str) -> Result<()> {
        if s.contains("not available in your country")
            || s.contains("latest free chapters in your location")
        {
            return Err(Error::NotFound);
        }
        let pages = required(
            rx!(r"(?:var pages\s*=\s*|<strong>Length</strong>\s*)(\d+)"),
            s,
        )?;
        let n = first(rx!(r"var pages\s*=\s*(\d+)"), s)
            .unwrap_or(pages)
            .parse::<usize>()
            .map_err(|_| Error::Protocol)?;
        let id = leaf(u);
        let slug = u.path().rsplit('/').nth(2).ok_or(Error::Protocol)?;
        self.title = Some(format!("{id}_{slug}"));
        for i in 0..=n {
            if self.full() {
                break;
            }
            let mut link = u.clone();
            link.set_fragment(Some(&format!("page={i}&access={}", i - i % 2)));
            self.push(Entry::new(link).with_name(Some(format!("{id}_{slug}_{i:03}.jpg"))));
        }
        Ok(())
    }
    fn room(&mut self, s: &str) -> Result<()> {
        if s.contains("[-1") && !s.contains("\"files\"") {
            return Err(Error::PasswordRequired);
        }
        let data = json(
            required(rx!(r#""files"\s*:\s*(\[\s*(?:\[.*?\]\s*,?\s*)*\])"#), s)
                .map_err(|_| Error::Unsupported)?,
        )?;
        for row in list(&data)? {
            let name = field(&row[1])?;
            let mut link = url("https://volafile.org/download")?;
            link.path_segments_mut()
                .map_err(|()| Error::Protocol)?
                .push(field(&row[0])?)
                .push(name);
            self.push(
                Entry::new(link)
                    .with_name(Some(name.to_owned()))
                    .with_size(number(&row[3]).ok()),
            );
        }
        Ok(())
    }
}
