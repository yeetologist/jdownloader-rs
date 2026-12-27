use super::{
    Api, Crawler, Error, Url,
    api::{field, json},
    decode, digits, extension, first, last, rx, title, values,
};
use std::collections::HashSet;
fn maximum(html: &str) -> usize {
    values(rx!(r"<option[^>]*>\s*(\d+)\s*</option>"), html)
        .iter()
        .filter_map(|s| s.parse().ok())
        .fold(0, usize::max)
}
impl<A: Api> Crawler<'_, A> {
    pub(super) fn tx(&mut self, html: &str) -> Result<(), Error> {
        let path = self.root.path().to_owned();
        let Some(ch) = last(&path)
            .strip_prefix("chapter-")
            .filter(|_| path.trim_end_matches('/').matches('/').count() == 3)
        else {
            self.links(values(rx!(r#"<li[^>]+class\s*=\s*["'][^"']*wp-manga-chapter[^"']*["'][^>]*>\s*<a[^>]+href\s*=\s*["']([^"']+)"#),html));
            return Ok(());
        };
        let name = path
            .split('/')
            .nth(2)
            .ok_or(Error::Protocol)?
            .replace('-', " ");
        self.package(&format!("{name} - Chapter {ch}"));
        let urls = values(
            rx!(
                r#"<img[^>]+id\s*=\s*["']\s*image-\d+\s*["'][^>]+data-src\s*=\s*["']([^"']+)["'][^>]+class\s*=\s*["']\s*wp-manga-chapter-img"#
            ),
            html,
        );
        let width = digits(urls.len());
        for (i, u) in urls.iter().enumerate() {
            if self.full() {
                break;
            }
            let ext = extension(u).replace("jpeg", "jpg");
            self.add(u, Some(format!("{name}_{ch}_{:0width$}.{ext}", i + 1)));
        }
        Ok(())
    }
    pub(super) fn numbered(&mut self, html: &str) -> Result<(), Error> {
        if rx!(r"has been licensed|mangaread_next_info|not avai[l]?able yet|cannot be found")
            .is_match(html)
        {
            return Err(Error::NotFound);
        }
        let path = self.root.path().trim_end_matches('/').to_owned();
        if self.host == "fanfox.net" {
            return self.fox(&path, html);
        }
        let slug = path.split('/').nth(2).ok_or(Error::Protocol)?;
        let ch = first(rx!(r"^/manga/[^/]+/(?:v\d+/)?c([\d.]+)"), &path).ok_or(Error::Protocol)?;
        let (main, extra) = ch.split_at(ch.bytes().take_while(|b| *b != b'.').count());
        let n = main.parse::<u32>().map_err(|_| Error::Protocol)?;
        self.package(&format!("{slug}_chapter_{ch}"));
        let town = self.host == "mangatown.com";
        let ext = if town {
            first(rx!(r#"/store/manga/[^"']+\d+\.([a-z0-9]+)"#), html).ok_or(Error::Protocol)?
        } else {
            first(rx!(r#"\.([a-z]+)\?v=\d+" id="image""#), html).map_or("jpg", |e| e)
        };
        let count = maximum(html).max(usize::from(town));
        let prefix = if town {
            format!("https://www.mangatown.com/manga/{slug}/c{ch}")
        } else {
            path.clone()
        };
        let name = |i: usize| Some(format!("{slug}_{n:04}{extra}_{i:03}.{ext}"));
        if count == 0 {
            for (i, url) in values(rx!(r#"class="image" src="([^"]+)"#), html)
                .iter()
                .enumerate()
                .skip(1)
            {
                if self.full() {
                    break;
                }
                self.add(url, name(i));
            }
        } else {
            for i in 1..=count.min(self.options.max_items) {
                self.add(&format!("{prefix}/{i}.html"), name(i));
            }
        }
        Ok(())
    }
    fn fox(&mut self, path: &str, html: &str) -> Result<(), Error> {
        if path.matches('/').count() == 2 {
            let mut lists = values(
                rx!(r#"id="list-\d+"(.*?)class="detail-main-list-more""#),
                html,
            );
            if lists.is_empty() {
                lists.push(html);
            }
            for list in lists {
                self.links(values(
                    rx!(r#"["'](/manga/[^"']+/c[\d.]+/\d+\.html)["']"#),
                    list,
                ));
            }
            return Ok(());
        }
        let t = title(html)
            .or_else(|| {
                first(
                    rx!(r"<title>(.*?) - Read .*? Online - Page 1</title>"),
                    html,
                )
            })
            .ok_or(Error::Protocol)?;
        let mut name = decode(rx!(r"Page\s*\d+").replace_all(t, "").trim());
        let numbers = values(rx!(r"[:\\]\s+(\d+)\s+"), &name);
        if let [start, _, .., end] = numbers.as_slice() {
            let raw = first(rx!(r"^(.*?)\s*\d+\s*[:\\]"), &name)
                .or_else(|| path.split('/').nth(2))
                .ok_or(Error::Protocol)?;
            name = format!("{raw} chapter {start}-{end}");
        }
        self.package(&name);
        let count = first(rx!(r"var imagecount\s*=\s*(\d+)"), html)
            .or_else(|| first(rx!(r"of (\d+)"), html))
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|n| *n > 0)
            .or_else(|| {
                values(rx!(r#"data-page="(\d+)""#), html)
                    .iter()
                    .filter_map(|s| s.parse().ok())
                    .max()
            })
            .ok_or(Error::Empty)?;
        let width = digits(count).clamp(2, 4);
        for i in 1..=count.min(self.options.max_items) {
            self.add(
                &format!("{path}/{i}.html"),
                Some(format!("{name} – page {i:0width$}.jpg")),
            );
        }
        Ok(())
    }
    pub(super) fn union(&mut self, html: &str, url: &Url) -> Result<(), Error> {
        let p = self.root.path().to_owned();
        let slug = p.split('/').nth(2).ok_or(Error::Protocol)?;
        if p.starts_with("/leitor/") {
            if !url.path().starts_with("/leitor/") {
                return Err(Error::NotFound);
            }
            let name = format!("{slug}_chapter_{}", last(&p));
            self.package(&percent_encoding::percent_decode_str(&name).decode_utf8_lossy());
            let mut links = values(rx!(r#"data-lazy=["'](http[^<>"']+)"#), html);
            if links.is_empty() {
                links = values(
                    rx!(r#"<img\s*src=["']([^"']+\.(?:jpe?g|png|gif))["']"#),
                    html,
                );
            }
            self.links(links);
        } else {
            if !url.path().starts_with("/manga/") {
                return Err(Error::NotFound);
            }
            self.package(slug);
            self.links(values(
                rx!(r#"["'](https?://(?:unionmangas|unionleitor)\.[a-z0-9]+/leitor/[^"']+)"#),
                html,
            ));
        }
        Ok(())
    }
    pub(super) fn mangahost(&mut self, html: &str) -> Result<(), Error> {
        if let Some(t) = first(rx!(r"<title>(.*?)(?:\s*\|[^<]*)?</title>"), html) {
            self.package(t);
        }
        let mut urls = vec![];
        if html.contains("var images") {
            let webp = rx!(r"(jpe?g|png)\.webp").is_match(html);
            let host = self
                .root
                .host_str()
                .ok_or(Error::Protocol)?
                .trim_start_matches("www.");
            for raw in values(
                rx!(
                    r#"(https?://(?:img\.[\w.-]+|img-host\.filestatic\d+\.xyz)/(?:br/)?(?:images|mangas_files)/[^<>"']+\.(?:webp|jpe?g|png))"#
                ),
                html,
            ) {
                if (raw.contains(&format!("//img.{host}/"))
                    || raw.contains("//img-host.filestatic"))
                    && webp == extension(raw).eq_ignore_ascii_case("webp")
                {
                    urls.push(raw.to_owned());
                }
            }
        } else {
            let pages =
                json(first(rx!(r"var pages\s*=\s*(\[.*?\])\s*;"), html).ok_or(Error::Empty)?)?;
            for page in pages.as_array().ok_or(Error::Protocol)? {
                urls.push(field(&page["url"])?.to_owned());
            }
        }
        for url in urls {
            if self.full() {
                break;
            }
            self.add(
                &url.replace("/images/", "/mangas_files/")
                    .replace(".webp", ""),
                None,
            );
        }
        Ok(())
    }
    pub(super) fn wie(&mut self, html: &str) -> Result<(), Error> {
        let manga = first(
            rx!(r#"href\s*=\s*["'][^"']*/manga/[^"']+\.html["'][^>]*>\s*([^<]+)"#),
            html,
        )
        .ok_or(Error::Protocol)?;
        let ch = first(
            rx!(r#"href\s*=\s*["'][^"']*/chapter/[^>]*>[^<]*(?:Kapitel|Chapter) (\d+)"#),
            html,
        )
        .ok_or(Error::Protocol)?;
        let name = format!("{}-Kapitel_{ch}", decode(manga.trim()));
        self.package(&name);
        let prefix = format!("{}-", last(self.root.path()));
        let pages: Vec<_> = values(
            rx!(r#"<option value=["'][^"']*?(/chapter/[^/]+/\d+-\d+\.html)"#),
            html,
        )
        .into_iter()
        .filter(|s| last(s).starts_with(&prefix))
        .collect();
        let width = digits(pages.len());
        let mut seen = HashSet::new();
        for (i, path) in pages
            .into_iter()
            .filter(|s| seen.insert(*s))
            .take(self.options.max_pages)
            .enumerate()
        {
            if self.full() {
                break;
            }
            let page;
            let body = if i == 0 {
                html
            } else {
                page = self.fetch(path)?;
                self.referer = page.url;
                &page.body
            };
            let image = first(
                rx!(r#"img\s+id=['"]comicpic['"][^>]*src=['"](https?://[^'"]+)"#),
                body,
            )
            .ok_or(Error::Protocol)?;
            self.add(
                image,
                Some(format!(
                    "{name}-Seite_{:0width$}.{}",
                    i + 1,
                    extension(image)
                )),
            );
        }
        Ok(())
    }
}
