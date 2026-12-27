use super::{
    Crawler, Entry, Error, HashSet, HeaderMap, Page, Result, Url, decode, field, first, join, leaf,
    now, number, rows, rx, site_host, size, url, url_name, values,
};

impl Crawler<'_> {
    pub(super) fn icer(&mut self, u: &Url) -> Result<()> {
        let data = self.data(&url(&format!(
            "https://icerbox.com/api/v1/folder?id={}",
            leaf(u)
        ))?)?;
        let root = data.get("data").unwrap_or(&data);
        self.title = root["name"].as_str().map(str::to_owned);
        for item in rows(&root["files"]) {
            if let Ok(id) = field(&item["id"]) {
                self.push(
                    Entry::new(url(&format!("https://icerbox.com/{id}"))?)
                        .with_size(number(&item["size"]))
                        .with_name(item["name"].as_str().map(str::to_owned)),
                );
                if self.full() {
                    return Ok(());
                }
            }
        }
        for item in rows(&root["folders"]) {
            if let Ok(id) = field(&item["id"]) {
                self.add(&format!("https://icerbox.com/folder/{id}"))?;
            }
            if self.full() {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn jianguoyun(&mut self, u: &Url) -> Result<()> {
        let id = leaf(u);
        let p = self.get(u)?;
        if p.body.contains(r#"class="owner"><"#) {
            return Err(Error::NotFound);
        }
        let info = first(rx!(r"var PageInfo\s*=\s*(\{.*?\});"), &p.body).unwrap_or(&p.body);
        let name = first(rx!(r"name\s*:\s*'([^']+)'"), info).map(decode);
        if rx!(r"isdir\s*:\s*false").is_match(info) {
            let len = first(rx!(r"size\s*:\s*'(\d+)'"), info).and_then(|n| n.parse().ok());
            let link = if let Some(raw) = first(rx!(r"photoURL:\s*'([^']+)'"), info) {
                url(raw)?
            } else {
                let mut api = url(&format!(
                    "https://www.jianguoyun.com/d/ajax/fileops/pubFileLink?k={id}"
                ))?;
                api.query_pairs_mut()
                    .append_pair("name", name.as_deref().ok_or(Error::Protocol)?)
                    .append_pair("forwin", "1")
                    .append_pair("_", &now().to_string());
                url(field(&self.data(&api)?["url"])?)?
            };
            self.push(Entry::new(link).with_name(name).with_size(len));
            return Ok(());
        }
        self.title = name.or_else(|| Some(id.to_owned()));
        let root = "https://www.jianguoyun.com";
        let mut browse = url(&format!("{root}/d/ajax/dirops/pubDIRBrowse?hash={id}"))?;
        if let Some(dir) = u.fragment().and_then(|s| s.strip_prefix("dir=")) {
            let path = percent_encoding::percent_decode_str(dir).decode_utf8_lossy();
            browse.query_pairs_mut().append_pair("relPath", &path);
        } else {
            browse.set_query(Some(&format!("hash={id}&relPath=/")));
        }
        browse
            .query_pairs_mut()
            .append_pair("_", &now().to_string());
        let data = self.data(&browse)?;
        if data["errorCode"] == "UnAuthorized" {
            return Err(Error::AccountRequired);
        }
        for item in rows(&data["objects"]) {
            let path = field(&item["relPath"])?;
            let encoded: String = url::form_urlencoded::byte_serialize(path.as_bytes()).collect();
            if field(&item["type"])? == "directory" {
                self.add(&format!("{root}/p/{id}#dir={encoded}"))?;
            } else {
                let link = url(&format!(
                    "{root}/d/ajax/dirops/pubDIRLink?k={id}&dn=null&p={encoded}&forwin=1&_={}",
                    now()
                ))?;
                let resolved = self.data(&link)?;
                let link = url(field(&resolved["url"])?)?;
                let name = path.rsplit('/').next().map(str::to_owned);
                self.push(
                    Entry::new(link)
                        .with_name(name)
                        .with_size(number(&item["size"]).filter(|&n| n > 0)),
                );
            }
            if self.full() {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn imagenetz(&mut self, p: &Page) -> Result<()> {
        let b = &p.body;
        if b.contains("Diese Datei existiert nicht mehr") {
            return Err(Error::NotFound);
        }
        let links = values(
            rx!(
                r#"gDownloadLink['"]\s+value=['"](https?://(?:www\.)?imagenetz\.de/[a-z0-9]+)['"]"#
            ),
            b,
        )
        .collect::<Vec<_>>();
        if links.is_empty() {
            if p.url.path().contains("/filesgroup/") {
                return Err(Error::Protocol);
            }
            let name = first(
                rx!(r#"(?:class=['"](?:dfname|ig-file-name)['"]>|data-title=")([^<"]+)"#),
                b,
            )
            .map(decode);
            let len = first(
                rx!(r#"(?:<small>|ig-file-meta['"]>)\s*([\d.,]+\s*[a-z]+)"#),
                b,
            )
            .and_then(|v| size(v, None));
            self.push(Entry::new(p.url.clone()).with_name(name).with_size(len));
            return Ok(());
        }
        self.title = first(rx!(r#"panel-title text-strong['"][^>]*>([^<]+)"#), b).map(decode);
        let meta = rx!(r##"href=["']#file\d+["'][^>]*>([^<]+)<small>([^<]+)</small>"##)
            .captures_iter(b)
            .collect::<Vec<_>>();
        let paired = meta.len() == links.len();
        for (i, link) in links.into_iter().enumerate() {
            let mut e = Entry::new(url(link)?);
            if paired && let Some(c) = meta.get(i) {
                e = e
                    .with_name(c.get(1).map(|s| decode(s.as_str())))
                    .with_size(c.get(2).and_then(|s| size(s.as_str(), None)));
            }
            self.push(e);
            if self.full() {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn infidrive(&mut self, p: &Page) -> Result<()> {
        let b = p.body.replace("\\\"", "\"").replace("\\/", "/");
        if rx!(r"File Not Found\s*</h1>").is_match(&b) {
            return Err(Error::NotFound);
        }
        for id in values(rx!(r#""file_id"\s*:\s*"([a-z0-9_-]+)""#), &b) {
            self.add(&format!("https://drive.google.com/file/d/{id}"))?;
            if self.full() {
                return Ok(());
            }
        }
        if let Some(raw) = first(rx!(r#""url"\s*:\s*"(https?://[^"]+)"#), &b) {
            let name = first(rx!(r#"class="text-xl font-semibold"[^>]*>([^<]+)"#), &b)
                .or_else(|| first(rx!(r"<title>Download ([^<]+) \| InfiDrive"), &b))
                .map(decode);
            let len = first(rx!(r"Size:\s*<b>([^<]+)</b>"), &b).and_then(|s| size(s, None));
            self.push(Entry::new(url(raw)?).with_name(name).with_size(len));
        } else if b.contains("userEmail") || self.items.is_empty() {
            return Err(Error::CaptchaRequired);
        }
        Ok(())
    }
    pub(super) fn hotfiles(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        let id = leaf(&p.url);
        if !rx!(r"^\d+$").is_match(id) || p.body.contains("A PHP Error was encountered") {
            return Err(Error::NotFound);
        }
        self.title = first(rx!(r"/download/([^/]+)/"), u.path()).and_then(url_name);
        let mut seen = HashSet::new();
        for host in values(rx!(r#"data-host=["']([^"']+)["']"#), &p.body)
            .filter(|h| seen.insert(*h))
            .take(self.options.max_pages)
        {
            let target = join(&p.url, &format!("/fisier/redirect/{host}/{id}"))?;
            if let Some(link) = self
                .request(&target, &HeaderMap::new(), None, false)?
                .location
                && !matches!(site_host(&link), Some("hotfil.es" | "hotfiles.eu"))
            {
                self.push(Entry::new(link));
            }
            if self.full() {
                break;
            }
        }
        if seen.is_empty() {
            return Err(Error::NotFound);
        }
        Ok(())
    }
}
