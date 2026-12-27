use super::{
    Entry, Error, Folder, HeaderMap, Page, Url, Value, Web, api, checked, decode, first, header,
    parse_http_url, rx, size, url_name,
};
use percent_encoding::percent_decode_str;

pub(super) fn clean(raw: &str) -> String {
    decode(raw).trim().to_owned()
}
pub(super) fn link(base: &Url, raw: &str) -> Result<Url, Error> {
    parse_http_url(raw, Some(base)).ok_or(Error::Protocol)
}
fn path_of(url: &Url) -> Result<String, Error> {
    let path = first(rx!(r"^/files/(.+)$"), url.path()).ok_or(Error::Protocol)?;
    Ok(clean(
        &percent_decode_str(path.trim_end_matches('/')).decode_utf8_lossy(),
    ))
}
impl Folder<'_> {
    pub(super) fn directory(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        let r = web.get_headers(&self.url, &HeaderMap::new())?;
        let status = r.status().as_u16();
        let h = r.headers();
        let mime = h
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        let disposition = h
            .get(header::CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok());
        let myrient = self.site == "myrient.erista.me";
        if r.status().is_success()
            && (disposition.is_some_and(|d| rx!(r"attachment").is_match(d))
                || !mime.is_empty() && !rx!(r"^text/|html|json|javascript").is_match(mime))
        {
            let name = jd_form::disposition::filename(disposition).or_else(|| url_name(self.id()));
            let len = h
                .get(header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok()?.parse().ok());
            if myrient {
                self.package = path_of(&self.url)?
                    .rsplit_once('/')
                    .map(|(p, _)| p.to_owned());
            }
            self.add(
                Entry::new(self.url.clone())
                    .with_name(name)
                    .with_size(len)
                    .with_subdir(self.package.clone()),
            );
            return Ok(());
        }
        let mut url = self.url.clone();
        if myrient && !url.path().ends_with('/') {
            url.path_segments_mut()
                .map_err(|()| Error::Protocol)?
                .push("");
        }
        let page = checked(Page {
            url,
            status,
            body: crate::hostweb::read_text(r)?,
            html: true,
            downloadable: false,
        })?;
        if myrient {
            self.myrient(&page)
        } else {
            self.solid(&page)
        }
    }
    fn myrient(&mut self, p: &Page) -> Result<(), Error> {
        self.package = Some(path_of(&p.url)?);
        let mut parent = false;
        for row in rx!(r"<tr\b[^>]*>(.*?)</tr>").find_iter(&p.body) {
            let Some(href) = first(
                rx!(r#"<td class=["']link["']>.*?<a href=["']([^"']+)"#),
                row.as_str(),
            ) else {
                continue;
            };
            let Some(len) = first(rx!(r#"<td class=["']size["']>([^<]+)"#), row.as_str()) else {
                continue;
            };
            if matches!(href, "./" | "../" | "..") {
                parent = true;
                continue;
            }
            let url = link(&p.url, href)?;
            let mut entry = Entry::new(url);
            if len.trim() != "-" && !href.ends_with('/') {
                let name = entry
                    .url
                    .path_segments()
                    .and_then(|mut s| url_name(s.next_back()?));
                entry = entry.with_name(name).with_size(size(len, None));
            }
            self.add(entry.with_subdir(self.package.clone()));
            if self.full() {
                break;
            }
        }
        if !parent && self.items.is_empty() {
            return Err(Error::Protocol);
        }
        Ok(())
    }
    fn solid(&mut self, p: &Page) -> Result<(), Error> {
        let offline = rx!(
            r">\s*Not found\s*<|We couldn't find the file you requested|This folder is empty\.|This file/folder has been disabled"
        );
        if offline.is_match(&p.body) {
            return Err(Error::NotFound);
        }
        self.package = Some(clean(
            first(rx!(r#"<h1 class=["']node-name["']>([^<]+)"#), &p.body)
                .or_else(|| first(rx!(r"<title>([^<]+?)(?:-|\|) Solidfiles</title>"), &p.body))
                .unwrap_or_else(|| self.id()),
        ));
        let list = first(rx!(r"<ul\b[^>]*>(.*?)</ul>"), &p.body).unwrap_or_default();
        for c in
            rx!(r#"<a href=["'](/(?:d|v|folder)/[^"']+)["'][^>]*>([^<]+)</a>"#).captures_iter(list)
        {
            let mut entry = Entry::new(link(&p.url, &c[1])?);
            if !c[1].starts_with("/folder/") {
                entry = entry.with_name(Some(clean(&c[2]).replace(' ', "_")));
            }
            self.add(entry.with_subdir(self.package.clone()));
            if self.full() {
                break;
            }
        }
        if self.items.is_empty() && !p.body.contains("file-list") {
            self.add(Entry::new(p.url.clone()));
        }
        Ok(())
    }
    pub(super) fn sim(&mut self, p: &Page) -> Result<(), Error> {
        if rx!(r">\s*No files in this folder").is_match(&p.body) {
            return Err(Error::Empty);
        }
        self.package = first(rx!(r"<h4>Folder:\s*([^<]+)"), &p.body).map(clean);
        let parent = first(
            rx!(r#"Back to parent:\s*</strong>\s*<a href=["']/folder/(\d+)"#),
            &p.body,
        );
        for c in rx!(r#"(/download/\d+/?)(?:["']>([^<]+)</a>\s*</td>\s*<td>([^<]+)</td>)?"#)
            .captures_iter(&p.body)
        {
            self.add(
                Entry::new(link(&p.url, &c[1])?)
                    .with_name(c.get(2).map(|s| clean(s.as_str())))
                    .with_size(c.get(3).and_then(|s| size(s.as_str(), None)))
                    .with_subdir(self.package.clone()),
            );
            if self.full() {
                return Ok(());
            }
        }
        for c in rx!(r"(/folder/(\d+)/?)").captures_iter(&p.body) {
            if &c[2] != self.id() && Some(&c[2]) != parent {
                self.add(Entry::new(link(&p.url, &c[1])?).with_subdir(self.package.clone()));
            }
            if self.full() {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn ufile(&mut self, p: &Page) -> Result<(), Error> {
        self.package = first(rx!(r"<h2>([^<]+)"), &p.body).map(clean);
        for block in rx!(r#"<div class=["']file-wrapper loaded text-center["']"#)
            .find_iter(&p.body)
            .map(|m| m.end())
        {
            let row = p.body[block..]
                .split("file-wrapper")
                .next()
                .ok_or(Error::Protocol)?;
            let href = first(rx!(r#"href=["']([^"']+)"#), row).ok_or(Error::Protocol)?;
            let name = first(rx!(r#"class=["']name["'] title=["']([^"']+)"#), row).map(clean);
            let len = first(
                rx!(r#"class=["']expiry["'][^>]*>\s*([\d.,]+\s*[a-z]+)"#),
                row,
            )
            .and_then(|s| size(s, None));
            self.add(
                Entry::new(link(&p.url, href)?)
                    .with_name(name)
                    .with_size(len),
            );
            if self.full() {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn work(&mut self, p: &Page, protected: bool) -> Result<(), Error> {
        self.package = first(rx!(r"<td>\s*Archivname[^<]*</td>\s*<td>([^<]+)"), &p.body).map(clean);
        let table = first(rx!(r"<table[^>]*>(.*?)</table>"), &p.body).unwrap_or_default();
        for row in table.split("</tr>") {
            let Some(href) = first(rx!(r#"(/file/[^"'\s<>]+)"#), row) else {
                continue;
            };
            let name = first(rx!(r#"class=["']filename[^"']*["']>\s*<p>([^<]+)"#), row)
                .or_else(|| {
                    first(
                        rx!(r#"class=["']filecontent["'][^>]*data-content=["']([^"']+)"#),
                        row,
                    )
                })
                .or_else(|| first(rx!(r#"td-overflow["']>\s*<b>([^<]+)"#), row))
                .map(clean);
            let len = first(
                rx!(r#"class=["'](?:filesize[^"']*|vertical-middle text-right)["']>\s*([^<]+)"#),
                row,
            )
            .and_then(|s| size(s, None));
            self.add(
                Entry::new(link(&p.url, href)?)
                    .with_name(name)
                    .with_size(len)
                    .with_password(if protected {
                        self.options.password.clone()
                    } else {
                        None
                    }),
            );
            if self.full() {
                break;
            }
        }
        if self.items.is_empty() {
            return Err(if p.body.contains(self.id()) && p.body.contains("0.00 B") {
                Error::NotFound
            } else {
                Error::Protocol
            });
        }
        Ok(())
    }
    pub(super) fn qiwi(&mut self, p: &Page) -> Result<(), Error> {
        self.package = Some(first(rx!(r"<title>([^<]+)"), &p.body).map_or_else(
            || self.id().to_owned(),
            |s| {
                rx!(r"\s*• Download$")
                    .replace_all(&clean(s), "")
                    .into_owned()
            },
        ));
        let html = p.body.replace("\\\"", "\"").replace("\\/", "/");
        let files = rx!(r#""files"\s*:\s*"#).find(&html).and_then(|m| {
            serde_json::Deserializer::from_str(&html[m.end()..])
                .into_iter::<Value>()
                .next()?
                .ok()
        });
        if let Some(rows) = files
            .as_ref()
            .and_then(Value::as_array)
            .filter(|v| !v.is_empty())
        {
            for row in rows.iter().take(self.options.max_items) {
                let url = link(&p.url, &format!("/file/{}", api::field(row, "slug")?))?;
                self.add(
                    Entry::new(url)
                        .with_name(Some(api::field(row, "fileName")?))
                        .with_size(api::bytes(&row["fileSize"]))
                        .with_subdir(self.package.clone()),
                );
            }
        } else {
            self.qiwi_files(&p.url, &html)?;
        }
        for c in rx!(r#"(/folder/[a-f0-9]{24})["']"#).captures_iter(&html) {
            let url = link(&p.url, &c[1])?;
            if url.path() != self.url.path() {
                self.add(Entry::new(url).with_subdir(self.package.clone()));
            }
            if self.full() {
                break;
            }
        }
        Ok(())
    }
    fn qiwi_files(&mut self, base: &Url, html: &str) -> Result<(), Error> {
        let mut rows = std::collections::HashMap::new();
        let names = rx!(
            r#"DownloadButton_FileName_[^>]*>\s*<p>([^<]+)</p>\s*<a [^>]*href=["'][^"']*?(/file/[^"']+)"#
        );
        for c in names.captures_iter(html) {
            rows.entry(c[2].to_owned()).or_insert((None, None)).0 = Some(clean(&c[1]));
        }
        let sizes = rx!(
            r#"FileSize_[^>]*>([^<]+)</div>\s*</div>\s*</div>\s*<div><a [^>]*href=["'][^"']*?(/file/[^"']+)"#
        );
        for c in sizes.captures_iter(html) {
            rows.entry(c[2].to_owned()).or_insert((None, None)).1 = size(&c[1], None);
        }
        for c in rx!(r#"(/file/[\w-]+)"#).captures_iter(html) {
            let (name, len) = rows.remove(&c[1]).unwrap_or_default();
            self.add(
                Entry::new(link(base, &c[1])?)
                    .with_name(name)
                    .with_size(len)
                    .with_subdir(self.package.clone()),
            );
            if self.full() {
                break;
            }
        }
        Ok(())
    }
}
