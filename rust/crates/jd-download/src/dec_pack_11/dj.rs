use super::{
    Crawler, DJ, Entry, Error, HeaderMap, Page, Result, Url, decode, extract_href_urls,
    extract_plaintext_urls, field, first, json, leaf, required, rx, site_host, title, url, values,
};

impl Crawler<'_> {
    pub(super) fn dj(&mut self, u: &Url) -> Result<()> {
        if rx!(r"/(?:source|download|prelisten)/\d+/").is_match(u.path()) {
            let mut target = u.clone();
            if u.path().contains("/prelisten/")
                && !rx!(r"\.mp3$").is_match(u.path())
                && !u.path().ends_with('/')
            {
                target.set_path(&format!("{}/", u.path()));
            }
            self.push(Entry::new(target));
            return Ok(());
        }
        let p = self.request(
            u,
            &HeaderMap::new(),
            None,
            self.site != "pdj.cc" && !u.path().contains("/prelisten_m3u/"),
        )?;
        if let Some(target) = p.location {
            self.push(Entry::new(target));
            return Ok(());
        }
        let b = &p.body;
        if b.contains("<title>404") || b.contains("Page not found :(") {
            return Err(Error::NotFound);
        }
        if u.path().starts_with("/audio/") {
            let data = json(b)?;
            let raw = field(&data["playlist"]["item"][0]["play"]["@download_url"])?;
            if rx!(r"/audio/\d+\.json$").is_match(raw) {
                return Err(Error::Protocol);
            }
            return self.add(raw);
        }
        if u.path().contains("/foto/") {
            return self.photos(&p);
        }
        if u.path().contains("/groups/") {
            let frame = first(
                rx!(r#"(<div class="dj_bblock">.*?</div>\s*</div>\s*</div>)"#),
                b,
            )
            .unwrap_or(b);
            self.title = title(b);
            for target in extract_href_urls(frame, u)
                .into_iter()
                .chain(extract_plaintext_urls(frame, None))
            {
                if site_host(&target).is_some_and(|s| DJ.contains(&s)) && target != *u {
                    self.push(Entry::new(target));
                }
            }
            return Ok(());
        }
        if u.path().contains("/prelisten_m3u/") {
            return self.add(required(rx!(r#"(https?://[^\s<>"']+\.mp3)"#), b)?);
        }
        let clean = b.replace("\\/", "/");
        let download=first(rx!(r#"<a (?:class="bigload1" promenade="\d+"|id="download_flasher") href="(https?://[^"]+/download/\d+/[^"]+)""#),b)
            .or_else(||first(rx!(r#""downloadURL":"(https?://[^"]+)"#),&clean))
            .or_else(||first(rx!(r#""URL":"(https?://[^"]+)"#),&clean));
        if download.is_none_or(|s| rx!(r"\.mp3$").is_match(s))
            && let Some(wav) = first(
                rx!(r#"href="(https?://[^"]+/(?:source|download)/[^"]+\.wav)""#),
                b,
            )
        {
            return self.add(wav);
        }
        if let Some(raw) = download {
            return self.add(raw);
        }
        if let Some(holder) = first(rx!(r"swf.addVariable\('jsonText', '(.*?)'\);"), b) {
            let decoded = percent_encoding::percent_decode_str(holder)
                .decode_utf8()
                .map_err(|_| Error::Protocol)?
                .replace("\\/", "/");
            return self.add(required(
                rx!(r#""play":\{"@url":"(https?://[^"]+)"#),
                &decoded,
            )?);
        }
        Err(Error::Empty)
    }
    fn photos(&mut self, p: &Page) -> Result<()> {
        let selected = first(rx!(r"#(?:foto|full)(\d+)"), p.url.as_str())
            .or_else(|| first(rx!(r"/foto/\d+/(\d+)"), p.url.path()));
        let b = &p.body;
        if selected.is_none() {
            let artist = first(rx!(r"&ndash; (.*?)</title>"), b);
            let album = first(rx!(r#"<meta name="title" content="([^"]+)"#), b)
                .or_else(|| first(rx!(r"<title>(.*?) &ndash;"), b));
            self.title = album
                .map(|a| decode(&artist.map_or_else(|| a.to_owned(), |s| format!("{s} - {a}"))));
        }
        for row in values(rx!(r"(\{\s*fotoID:\s*\d+[^}]+)"), b) {
            let id = required(rx!(r"fotoID:\s*(\d+)"), row)?;
            if selected.is_some_and(|n| n != id) {
                continue;
            }
            let raw = first(rx!(r"originalURL:\s*'(https?://[^']+)'"), row)
                .or_else(|| first(rx!(r"bigURL:\s*'(https?://[^']+)'"), row))
                .ok_or(Error::Protocol)?;
            let image = url(&raw.replace("/labeled/", "/"))?;
            let ext = leaf(&image).rsplit_once('.').map_or("jpg", |(_, ext)| ext);
            let file = first(rx!(r"title:\s*'([^']+)'"), row).map_or_else(
                || format!("{id}.{ext}"),
                |s| format!("{id} - {}.{ext}", decode(s)),
            );
            self.push(Entry::new(image).with_name(Some(file)));
        }
        Ok(())
    }
}
