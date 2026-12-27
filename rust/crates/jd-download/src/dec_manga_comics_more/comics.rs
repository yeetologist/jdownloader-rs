use super::{Api, Crawler, Error, api::json, decode, digits, extension, first, last, rx, values};
use std::collections::HashSet;
impl<A: Api> Crawler<'_, A> {
    pub(super) fn comics(&mut self, html: &str) -> Result<(), Error> {
        let path = self.root.path().trim_end_matches('/').to_owned();
        match self.host {
            "readallcomics.com" => self.read_all(&path, html),
            "readcomicsonline.ru" => self.ru(&path, html)?,
            "readmng.com" => self.read_mng(&path, html)?,
            "zipcomic.com" => {
                if rx!(r"<title>\s*Page Not Found").is_match(html) {
                    return Err(Error::NotFound);
                }
                let slug = last(&path).replace('-', " ");
                self.package(
                    first(
                        rx!(r#"<h1 class=["']?push-10["']?>Read online ([^<]+)"#),
                        html,
                    )
                    .map_or(slug.as_str(), |v| v),
                );
                let urls = values(
                    rx!(
                        r#"class=["']?img-responsive["']?\s+src=["'](https?://[^"']+)["']\s+alt=["'][^"']*Issue #"#
                    ),
                    html,
                );
                for (i, u) in urls.iter().enumerate().take(self.options.max_items) {
                    self.add(u, Some(format!("{slug}_{}.jpg", i + 1)));
                }
            }
            _ => self.newcomic(html),
        }
        Ok(())
    }
    fn newcomic(&mut self, html: &str) {
        if let Some(t) = first(
            rx!(
                r#"(?:og:)?(?:title|description)"[^>]*content=["'](?:\s*Watch\s*Couchtuner\s*)?([^"']+)\s+(?:online\s+for\s+free|\|)"#
            ),
            html,
        ) {
            self.package(t);
        }
        if let Some(block) = first(
            rx!(
                r#"newcomic-m-buttons"[^>]*>(.*?)<div[^>]+class\s*=\s*"newcomic-section newcomic-related""#
            ),
            html,
        ) {
            self.links(values(rx!(r#"<a[^>]+href\s*=\s*["']([^"']+)"#), block));
        }
        if self.items.is_empty() {
            self.links(values(
                rx!(r#"newcomic-mask-bottom[^>]*>\s*<a[^>]*href\s*=\s*["']([^"']+)"#),
                html,
            ));
            self.links(values(
                rx!(r#"<a[^>]+href\s*=\s*["']([^"']*/tags/[^"']+)["'][^>]*>(?:Previous|Next|\d+)"#),
                html,
            ));
        }
    }
    fn read_all(&mut self, path: &str, html: &str) {
        let t = first(
            rx!(r"<title>\s*([^<]+)\s+(?:&#124;|\|)\s+Read\s+All\s+Comics\s+Online"),
            html,
        )
        .or_else(|| self.root.host_str())
        .map_or(self.host, |s| s);
        let name = decode(t).replace('…', "");
        self.package(&name);
        if path.starts_with("/category/") {
            if let Some(block) = first(rx!(r#"<ul class=["']list-story["']>(.*?)</ul>"#), html) {
                self.links(values(rx!(r#"href=["']([^"']+)"#), block));
            }
            return;
        }
        for re in [
            rx!(r#"<img[^<]*src=["'](https?://[^"']+\d{2,}\.jpg)"#),
            rx!(r#"src=["'](https?://[^"']+)["']\s*alt=["'][^"']* Page \d+"#),
            rx!(r#"<img[^<]*src=["'](https?://[^"']+)"#),
        ] {
            let images = values(re, html);
            if !images.is_empty() {
                self.images(&images, &format!("{}_", name.trim()), None);
                break;
            }
        }
    }
    fn ru(&mut self, path: &str, html: &str) -> Result<(), Error> {
        let slug = path.split('/').nth(2).ok_or(Error::Protocol)?;
        let Some(ch) = path.split('/').nth(3) else {
            self.links(values(
                rx!(r#"chapter-title-rtl[^>]*>\s*<a[^>]*href\s*=\s*["']([^"']+)"#),
                html,
            ));
            return Ok(());
        };
        let name = first(
            rx!(r"<h3>\s*(?:<b>)?\s*([^<]+?)\s*(?:</b>)?\s*(?:<small>)?Release\s+Information"),
            html,
        )
        .map_or(slug, |s| s);
        self.package(name);
        let width = first(rx!(r#"id="chapter-list"(.*?)</ul>"#), html)
            .map_or(1, |s| digits(s.matches("<li").count()));
        let block =
            first(rx!(r#"<div[^>]+id=["']all["'][^>]*>(.*?)</div>"#), html).ok_or(Error::Empty)?;
        let urls = values(rx!(r#"data-src\s*=\s*["']([^"']+)"#), block);
        let n = ch.parse::<usize>().map_err(|_| Error::Protocol)?;
        self.images(&urls, &format!("{}_{n:0width$}_", decode(name)), None);
        Ok(())
    }
    fn read_mng(&mut self, path: &str, html: &str) -> Result<(), Error> {
        let slug = path.split('/').nth(1).ok_or(Error::Protocol)?;
        let name = first(rx!(r"<title>(?:Read\s+)?([^<]+)\s+-\s+Read"), html);
        if let Some(t) = name {
            self.package(t);
        }
        let Some(ch) = path.split('/').nth(2) else {
            for u in values(rx!(r#"<a href=["']([^"']+/[\d.a-z]+)/?["']"#), html) {
                if u.contains(&format!("/{slug}/")) {
                    self.add(u, None);
                }
            }
            return Ok(());
        };
        let mut images = values(
            rx!(r#"<img[^>]+src=["']([^"']+)["'][^>]+class=["']img-responsive["']"#),
            html,
        );
        let data;
        if images.is_empty() {
            if html.contains("is not available yet") {
                return Err(Error::NotFound);
            }
            let raw = first(rx!(r"ts_reader\.run\((\{.*?\})\);"), html).ok_or(Error::Empty)?;
            data = json(&raw.replace("''", "\"\""))?;
            images = data["sources"][0]["images"]
                .as_array()
                .ok_or(Error::Protocol)?
                .iter()
                .filter_map(serde_json::Value::as_str)
                .collect();
        }
        let count = values(rx!(r#"<option value=["']([^"']+)"#), html)
            .into_iter()
            .filter(|u| u.contains(&format!("{slug}/")))
            .collect::<HashSet<_>>()
            .len();
        let width = digits(count);
        let (main, suffix) = ch.split_at(ch.bytes().take_while(|b| *b != b'.').count());
        let number = main
            .parse::<usize>()
            .map_or_else(|_| ch.to_owned(), |n| format!("{n:0width$}{suffix}"));
        if name.is_none() {
            self.package(&format!("{slug}_Chapter_{number}"));
        }
        self.images(
            &images,
            &format!("{slug}_{number}_"),
            images.first().map(|u| extension(u)),
        );
        Ok(())
    }
}
