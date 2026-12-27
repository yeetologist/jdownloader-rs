use super::{Error, Gallery, HashSet, Method, Page, decode, first, join, leaf, rx, size, values};
use std::collections::HashMap;

impl Gallery<'_> {
    pub(super) fn anime(&mut self, p: &Page) {
        let fallback = leaf(&p.url);
        self.title(first(rx!(r"<h2[^>]*>([^<]+)"), &p.body).map_or(fallback, |s| s));
        let mut names = HashMap::new();
        for c in rx!(r#"<a href=['"]/img/(\d+)['"]>([^<]+)</a><br>[^<]+\(([^)]+)\)\s*<br>"#)
            .captures_iter(&p.body)
        {
            names.insert(c[1].to_owned(), (decode(c[2].trim()), size(&c[3], None)));
        }
        for id in values(rx!(r#"['"]/img/(\d+)['"]"#), &p.body) {
            if self.full() {
                break;
            }
            let (name, bytes) = match names.remove(id) {
                Some(pair) => pair,
                None => (format!("{id}.jpg"), None),
            };
            self.add(
                p,
                &format!("http://www.animegalleries.net/img/{id}"),
                Some(name),
                bytes,
                false,
            );
        }
        if let Some(next) = first(
            rx!(
                r#"class=['"]tableb_compact['"].*?class=['"]navmenu['"]>\s*<a href=['"](/album/\d+/page/\d+)"#
            ),
            &p.body,
        ) && let Ok(u) = join(&p.url, next)
        {
            self.schedule(u);
        }
    }

    pub(super) fn album(&mut self, p: &Page) -> Result<(), Error> {
        let h = &p.body;
        let pond = self.host == "imagepond.net";
        let id = leaf(&p.url);
        let (title, ids, names, base) = if pond {
            (
                rx!(r#"<h1 class=['"]text-2xl font-bold mb-2['"][^>]*>([^<]+)"#),
                rx!(r"/i/([a-z0-9_.-]+)"),
                rx!(r#"<p class=['"]mt-1\.5 text-xs text-gray-400 truncate['"][^>]*>([^<]+)"#),
                "https://www.imagepond.net/i/",
            )
        } else {
            (
                rx!(r"<title>\s*(?:ImageVenue.com\s*-)?\s*([^<]+)</title>"),
                rx!(r#"data-duid=['"]([a-z0-9]+)['"]"#),
                rx!(r#"class=['"]filename[^'"]*['"][^>]*title=['"]([^'"]+)"#),
                "https://www.imagevenue.com/",
            )
        };
        self.title(first(title, h).map_or(id, |v| v));
        let mut unique: HashSet<_> = self.seen.iter().map(leaf).collect();
        let ids: Vec<_> = values(ids, h)
            .filter(|v| !pond || unique.insert(*v))
            .collect();
        let names: Vec<_> = values(names, h).collect();
        let sizes: Vec<_> = values(rx!(r#"<span class=['"]size['"]>([^<]+)"#), h).collect();
        let exts: Vec<_> = values(rx!(r#"<span class=['"]extension['"]>([^<]+)"#), h).collect();
        let info = rx!(r"<span>(\d+) items\s*</span>\s*<span>(\d+[^<]+)</span>").captures(h);
        let total = info.as_ref().and_then(|c| c[1].parse::<u64>().ok());
        let estimate = info
            .and_then(|c| size(&c[2], None))
            .and_then(|s| s.checked_div(total?));
        for (i, id) in ids.iter().enumerate() {
            if self.full() {
                break;
            }
            let name = if names.len() == ids.len() {
                Some(decode(names[i].trim()))
            } else if pond {
                None
            } else {
                let ext = if exts.len() == ids.len() {
                    exts[i]
                } else {
                    "jpg"
                };
                Some(format!("{id}.{ext}"))
            };
            let bytes = if pond {
                estimate
            } else if sizes.len() == ids.len() {
                size(sizes[i], None)
            } else {
                None
            };
            self.add(p, &format!("{base}{id}"), name, bytes, false);
        }
        let n = self.page + 1;
        if pond {
            let next = format!("/a/{id}?page={n}");
            if total != Some(self.items.len() as u64) && h.contains(&next) {
                self.schedule(join(&p.url, &next)?);
            }
        } else if let Some(next) =
            values(rx!(r#"class=['"]page-link['"][^>]*href=['"]([^'"]+)"#), h)
                .find(|s| s.ends_with(&format!("?page={n}")))
        {
            let u = join(&p.url, next)?;
            if u.origin() == p.url.origin() {
                self.schedule(u);
            }
        }
        Ok(())
    }

    pub(super) fn profile(&mut self, p: &Page) -> Result<(), Error> {
        let html = &p.body;
        let profile = !self.root.path().starts_with("/m/");
        let albums = self.root.path().contains("/albums/");
        if !albums
            && let Some(title) = first(rx!(r"Browse photos from album &quot;([^<]+?)&quot;<"), html)
                .or_else(|| first(rx!(r"Title:\s*</th><td>([^<]+)"), html))
                .or_else(|| first(rx!(r"<title>(?:EroProfile\s*-\s*)?([^<]+?)(?:\s*-\s*EroProfile\s*)?</title>"), html))
        {
            let by = first(rx!(r">\s*by\s*<[^>]*>\s*<a\s*href[^>]*>\s*([^<]+)"), html);
            let name = by.map_or_else(|| title.to_owned(), |v| format!("{}-{title}", v.trim()));
            self.title(&rx!(r"\s*:\s*").replace_all(&name, "-"));
        }
        if !profile && !albums {
            for c in rx!(r#"<a href\s*=\s*['"](/m/(videos|photos)/view/([a-z0-9_-]+))['"]"#)
                .captures_iter(html)
            {
                let ext = if &c[2] == "videos" { "mp4" } else { "jpg" };
                self.add(
                    p,
                    &format!("https://www.eroprofile.com{}", &c[1]),
                    Some(format!("{}.{ext}", &c[3])),
                    None,
                    false,
                );
            }
        }
        for path in values(
            rx!(r#"<a href\s*=\s*['"](/m/(?:videos|photos)/albums?/[a-z0-9_-]+)['"]"#),
            html,
        ) {
            if path != self.root.path() {
                self.add(
                    p,
                    &format!("https://www.eroprofile.com{path}"),
                    None,
                    None,
                    false,
                );
            }
        }
        if self.items.is_empty() {
            return Err(if html.contains("boxCnt message-text-box") {
                Error::NotFound
            } else {
                Error::Protocol
            });
        }
        if !profile {
            for n in values(rx!(r#"\?pnum=(\d+)['"]"#), html) {
                if n != "1" {
                    self.schedule(join(&self.root, &format!("?pnum={n}"))?);
                }
            }
        }
        Ok(())
    }

    pub(super) fn imgsrc(&mut self, p: &Page) -> Result<(), Error> {
        if self.root.path() == "/main/user.php"
            && let Some((_, user)) = self.root.query_pairs().find(|(k, _)| k == "user")
        {
            let prefix = format!("/{user}/");
            for path in values(rx!(r#"href=['"](/[^<>'"]+\.html)['"]"#), &p.body) {
                if path.starts_with(&prefix) {
                    self.add(p, path, None, None, false);
                }
            }
            return Ok(());
        }
        let mut page = None;
        if self.page == 1 {
            let user = first(
                rx!(r#"rel=['"](?:canonical|alternate)['"] href=['"]https?://[^/]+/([^/"]+)/"#),
                &p.body,
            )
            .ok_or(Error::Protocol)?;
            let title = first(rx!(r"from '<strong>([^<]+)</strong>"), &p.body)
                .or_else(|| first(rx!(r"<title>(.*?)(?:\s*@\s*iMGSRC\.RU)?</title>"), &p.body))
                .ok_or(Error::Protocol)?;
            let title = title
                .rsplit_once('/')
                .filter(|(_, tail)| p.body.contains(&format!("alt='{}'", tail.trim())))
                .map_or(title, |(s, _)| s.trim());
            self.imgsrc_user = Some(decode(user.trim()));
            self.title(&format!("{user} @ {title}"));
            if let Some(path) = first(
                rx!(r#"['"](/main/tape\.php\?aid=\d+&(?:amp;)?id=\d+&(?:amp;)?pwd=[^'"]*)"#),
                &p.body,
            )
            .or_else(|| {
                first(
                    rx!(r#"href=['"](/[^'"]+)['"][^>]*>\s*all images on one page"#),
                    &p.body,
                )
            }) {
                let u = join(&p.url, path)?;
                if u != p.url {
                    let response = self.web.page(Method::Get, &u)?;
                    page = Some(self.access(response)?);
                }
            }
        }
        let p = page.as_ref().map_or(p, |v| v);
        let user = self.imgsrc_user.clone().ok_or(Error::Protocol)?;
        let gifs: HashSet<_> = values(rx!(r#"_(\d+)[a-z0-9]+\.gif['"]"#), &p.body).collect();
        for id in values(rx!(r#"id=['"]p(\d+)['"]"#), &p.body).chain(values(
            rx!(r#"/imgsrc\.ru_(\d+)[^'"]*['"][^>]*>\s*<img[^<]*class=['"]big fts"#),
            &p.body,
        )) {
            if self.full() {
                break;
            }
            let ext = if gifs.contains(id) { "gif" } else { "jpeg" };
            self.add(
                p,
                &format!("https://decryptedimgsrc.ru/{user}/{id}.html"),
                Some(format!("{id}.{ext}")),
                None,
                true,
            );
        }
        for path in values(rx!(r#"(/[^/'"<>]+/tape-\d+-\d+-\d{2,}[^'"<>]+)"#), &p.body) {
            let mut next = join(&p.url, path)?;
            if let Some(token) = &self.imgsrc_token
                && !next.query_pairs().any(|(k, _)| k == "pwd")
            {
                next.query_pairs_mut().append_pair("pwd", token);
            }
            self.schedule(next);
        }
        Ok(())
    }
}
