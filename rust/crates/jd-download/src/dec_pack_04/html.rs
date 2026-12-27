use super::{
    Entry, Error, Pack, Url, decode, first, join, leaf, parse_http_url, rx, size, title, values,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use md5::{Digest, Md5};
use std::fmt::Write;

impl Pack<'_> {
    pub(super) fn html(&mut self, u: &Url, s: &str) -> Result<(), Error> {
        match self.host {
            "ebay.com" => self.ebay(u, s),
            "etsy.com" | "elitebabes.com" => self.gallery(u, s),
            "exposure.co" => self.exposure(u, s),
            "efukt.com" => {
                if u.path() == "/" {
                    return Err(Error::NotFound);
                }
                if rx!(r"flashplayer|videoplayer_contents").is_match(s) {
                    self.add(Entry::new(self.root.clone()));
                    return Ok(());
                }
                self.package = Some(leaf(u).trim_end_matches(".html").to_owned());
                for re in [
                    rx!(r#"<a target="_blank" href="(/content/[^"]+)"#),
                    rx!(
                        r#"img\s+src\s*=\s*"(https?://media\.efukt\.com/[^"]+)"\s+(?:onerror=|alt="[^"]*"\s+class="image_content")"#
                    ),
                ] {
                    self.links(u, s, re);
                    if !self.items.is_empty() {
                        break;
                    }
                }
            }
            "fbjav.net" => {
                self.package = title(s);
                self.links(u, s, rx!(r#""thumbnailUrl"\s*:\s*"(https?://[^"]+)"#));
                if rx!(r"\bdtl\s*=").is_match(s) {
                    return Err(Error::Unsupported);
                }
                if self.items.is_empty() {
                    return Err(Error::Restricted);
                }
            }
            "fakku.net" => {
                if s.contains("id=\"error\"") {
                    return Err(Error::NotFound);
                }
                self.package = title(s);
                let thumbs = first(rx!(r"window\.params\.thumbs\s*=\s*(\[.*?\]);"), s)
                    .ok_or(Error::AccountRequired)?;
                let base = first(
                    rx!(r#"['"]((?:https?:)?//t\.fakku\.net/images/[^'"]+/images/)['"]"#),
                    s,
                )
                .ok_or(Error::Protocol)?;
                let name = self.package.clone().ok_or(Error::Protocol)?;
                for (i, n) in values(
                    rx!(r"/thumbs/(\d+)\.thumb\.jpg"),
                    &thumbs.replace("\\/", "/"),
                )
                .enumerate()
                {
                    if self.full() {
                        break;
                    }
                    self.add(
                        Entry::new(join(u, &format!("{base}{n}.jpg"))?)
                            .with_name(Some(format!("{name} - {:03}.jpg", i + 1))),
                    );
                }
                if self.items.is_empty() {
                    return Err(Error::Protocol);
                }
            }
            "emuparadise.me" if s.contains("Unforunately this file has been removed") => {
                return Err(Error::NotFound);
            }
            "emuparadise.me" => self.roms(u, s),
            "epubbooks.com" => return self.epub(u, s),
            _ => return Err(Error::Unsupported),
        }
        Ok(())
    }
    fn epub(&mut self, u: &Url, s: &str) -> Result<(), Error> {
        self.package = title(s);
        let (_, slug) = leaf(u).split_once('-').ok_or(Error::Protocol)?;
        self.package.get_or_insert_with(|| slug.to_owned());
        for li in values(
            rx!(r#"<li class="list-group-item clearfix"[^>]*>(.*?)</li>"#),
            s,
        ) {
            if self.full() {
                break;
            }
            let ext = match first(rx!(r"(Kindle|EPUB)"), li) {
                Some("Kindle") => "mobi",
                Some(_) => "epub",
                None => continue,
            };
            let path = first(rx!(r"(/downloads/\d+)"), li).ok_or(Error::Protocol)?;
            let bytes = first(rx!(r"(\d+ (?:KB|MB|GB))"), li).and_then(|v| size(v, Some(true)));
            self.add(
                Entry::new(join(u, path)?)
                    .with_size(bytes)
                    .with_name(Some(format!("{slug}.{ext}")))
                    .with_referer(Some(u.clone())),
            );
        }
        if self.items.is_empty() {
            return Err(Error::AccountRequired);
        }
        Ok(())
    }
    fn ebay(&mut self, u: &Url, s: &str) {
        let id = first(rx!(r"/itm/(\d+)"), u.path()).unwrap_or_default();
        self.package = Some(title(s).map_or_else(
            || id.to_owned(),
            |t| rx!(r"\s*\| eBay.\w+$").replace_all(&t, "").into_owned(),
        ));
        for re in [
            rx!(r#""maxImageUrl"\s*:\s*"([^"]+)"#),
            rx!(r#""ZOOM_GUID","URL":"(https?://[^"]+)"#),
            rx!(
                r#"<div\s*class\s*=\s*"ux-image-carousel-item[^>]*>\s*<img[^>]*src\s*=\s*["']?(https?[^"' >]+)"#
            ),
        ] {
            let height =
                |raw: &str| first(rx!(r"(\d+)\.jpg$"), raw).and_then(|s| s.parse::<u32>().ok());
            let max = values(re, s).filter_map(height).max();
            for raw in values(re, s).filter(|r| height(r) == max) {
                if self.full() {
                    break;
                }
                let clean = serde_json::from_str::<String>(&format!("\"{raw}\""))
                    .unwrap_or_else(|_| raw.to_owned());
                if let Some(url) = parse_http_url(&clean, None) {
                    let ext = leaf(&url).rsplit_once('.').map_or("jpg", |(_, x)| x);
                    let mut hash = String::new();
                    for byte in Md5::digest(raw) {
                        let _ = write!(hash, "{byte:02x}");
                    }
                    let name = format!("{id}_{hash}.{ext}");
                    self.add(Entry::new(url).with_name(Some(name)));
                }
            }
            if !self.items.is_empty() {
                break;
            }
        }
    }
    fn gallery(&mut self, u: &Url, s: &str) {
        let etsy = self.host == "etsy.com";
        let slug = leaf(u);
        let name = if etsy {
            first(
                rx!(r#"<h1[^>]+data-buy-box-listing-title\s*=\s*"true"[^>]*>\s*([^<]+)"#),
                s,
            )
            .or_else(|| first(rx!(r"<title>\s*([^<]+)\s+-\s+Etsy\.\w+"), s))
            .map_or_else(|| slug.to_owned(), |v| decode(v.trim()))
        } else {
            slug.replace('-', " ")
        };
        self.package = Some(name.clone());
        self.links(
            u,
            s,
            if etsy {
                rx!(r#"data-src-zoom-image\s*=\s*"([^"]+)"#)
            } else {
                rx!(r#""(https?://[^"]+)" data-width="\d+"#)
            },
        );
        let re = rx!(r#"<source src="(https?://[^"]+)"[^>]*type=.video/mp4"#);
        let single = !etsy && values(re, s).take(2).count() == 1;
        for raw in values(re, s) {
            if self.full() {
                break;
            }
            if let Some(url) = parse_http_url(raw, None) {
                self.add(Entry::new(url).with_name(single.then(|| format!("{name}.mp4"))));
            }
        }
        if !etsy && self.items.is_empty() {
            self.links(
                u,
                s,
                rx!(r#""(https?://cdn\.[^/]+/content/\d+/[\w-]+\.jpg)""#),
            );
        }
    }
    fn exposure(&mut self, u: &Url, s: &str) {
        self.package = title(s);
        let photos = first(rx!(r"photos\s*[:=]\s*(\[?\s*\{.*?)\s*</script"), s).unwrap_or_default();
        let meta = rx!(r#"property="og:image"\s*content=['"](https?://[^?"']+)"#);
        let fallback = rx!(r#"<meta\s*content=['"](https?://[^?"']+)"#);
        for raw in values(rx!(r#"asset_url"\s*:\s*"(https?://[^"?]+)"#), photos)
            .chain(values(if meta.is_match(s) { meta } else { fallback }, s))
        {
            if self.full() {
                break;
            }
            if let Some(url) = parse_http_url(raw, Some(u)) {
                let ext = leaf(&url).rsplit_once('.').map_or("jpg", |(_, e)| e);
                let name = format!("image_{:03}.{ext}", self.items.len() + 1);
                self.add(Entry::new(url).with_name(Some(name)));
            }
        }
    }
    fn roms(&mut self, u: &Url, s: &str) {
        let re = rx!(r#"["'](/[^/"']+/[^/"']+/\d+-download(?:-\d+)?)["']"#);
        if re.is_match(s) {
            self.package = Some(
                first(rx!(r#""name":\s*"([^"]+)"#), s).map_or_else(|| u.path().to_owned(), decode),
            );
            for raw in values(re, s) {
                if self.full() {
                    break;
                }
                let info = s.split_once(raw).and_then(|(_, tail)| {
                    rx!(r#"^"[^>]*>\s*Download ([^<]+)</a>\s*\(([^)]+)\)"#).captures(tail)
                });
                let Some(url) = parse_http_url(raw, Some(u)) else {
                    continue;
                };
                let mut entry = Entry::new(url);
                if let Some(c) = info {
                    let n = decode(c[1].trim());
                    let ext = if s.contains(&format!("{n}.7z")) {
                        "7z"
                    } else {
                        "zip"
                    };
                    entry = entry
                        .with_name(Some(format!("{n}.{ext}")))
                        .with_size(size(&c[2], Some(true)));
                }
                self.add(entry);
            }
            return;
        }
        self.links(
            u,
            s,
            rx!(r#"Info and Download" href="(/[^/"]+/[^/"]+/\d+)""#),
        );
        if !self.items.is_empty() {
            return;
        }
        let sizes: Vec<_> = values(rx!(r"Size:([^<]+)<br>"), s).collect();
        let urls = rx!(r#"Download:\s*<a href="([^"]+)""#);
        let count = values(urls, s).count();
        if count > 1 {
            self.package = Some(u.path().to_owned());
        }
        for (i, raw) in values(urls, s).enumerate() {
            if self.full() {
                break;
            }
            if let Some(url) = parse_http_url(raw, Some(u)) {
                let bytes = sizes
                    .get(i)
                    .filter(|_| count == sizes.len())
                    .and_then(|v| size(v, Some(true)));
                self.add(Entry::new(url).with_size(bytes));
            }
        }
    }
    pub(super) fn erotelki(&mut self, u: &Url, s: &str) -> Result<(), Error> {
        if u.path() != "/engine/go.php" {
            self.package = first(rx!(r"<title>(.*?) &raquo;"), s)
                .or_else(|| first(rx!(r#"<h1 class="title_h">(.*?)</h1>"#), s))
                .or_else(|| first(rx!(r#"content="NUDolls ([^"]+)"#), s))
                .map(decode)
                .or_else(|| {
                    leaf(u)
                        .split_once('-')
                        .map(|(_, v)| v.trim_end_matches(".html").replace('-', " "))
                });
        }
        for raw in u
            .query()
            .and_then(|q| q.strip_prefix("url="))
            .into_iter()
            .chain(values(rx!(r#"url=([^<>"']+)"#), s))
            .chain(values(rx!(r#"<a href="([^"'<>]+)" target="_blank""#), s))
            .chain(values(
                rx!(r#""(https?://(?:www\.)?erotelki\.org/uploads/posts/[^"]+)""#),
                s,
            ))
        {
            if self.full() {
                break;
            }
            if raw.contains("/engine/go.php") {
                continue;
            }
            let target = if raw.starts_with("aHR0") {
                String::from_utf8(STANDARD.decode(decode(raw)).map_err(|_| Error::Protocol)?)
                    .map_err(|_| Error::Protocol)?
            } else {
                raw.to_owned()
            };
            if let Some(url) = parse_http_url(&target, None) {
                self.add(Entry::new(url));
            }
        }
        Ok(())
    }
}
