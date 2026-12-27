use super::{
    Api, Crawler, Error, Page, Url, decode, first, is_container, last, parse_http_url, rx, title,
    values,
};
use std::collections::{HashSet, VecDeque};
impl<A: Api> Crawler<'_, A> {
    pub(super) fn dude(&mut self, mut page: Page) -> Result<(), Error> {
        let mut visited = HashSet::new();
        for n in 1..=self.options.max_pages {
            if page.body.contains("404 - Sorry, nothing found") {
                return Err(Error::NotFound);
            }
            visited.insert(page.url.clone());
            self.referer = page.url.clone();
            for cap in
                rx!(r#"title="([^"]{5,})"\s+href="(https?://hentaidude\.com/[^"]*(?:\d+|ova)/)""#)
                    .captures_iter(&page.body)
            {
                self.add(&cap[2], Some(format!("{}.mp4", decode(&cap[1]))));
                if self.full() {
                    return Ok(());
                }
            }
            if n == self.options.max_pages {
                break;
            }
            let Some(next) = first(
                rx!(r#"<a href="([^"]+)" class="styled-button">Next"#),
                &page.body,
            )
            .and_then(|s| parse_http_url(s, Some(&page.url))) else {
                break;
            };
            if visited.contains(&next)
                || super::site_host(&next) != Some(self.host)
                || !is_container(&next)
            {
                break;
            }
            page = self.fetch(next.as_str())?;
        }
        Ok(())
    }
    pub(super) fn stigma(&mut self, page: Page) -> Result<(), Error> {
        let mut queue = VecDeque::new();
        let mut seen = HashSet::from([page.url.clone()]);
        let mut current = page;
        for n in 1..=self.options.max_pages {
            let html = &current.body;
            let bookmark = first(rx!(r#"rel="bookmark"\s+title="([^"]+)""#), html);
            let frame = first(
                rx!(r#"<iframe\s+src="([^"]+)"\s+frameborder="0"\s+scrolling="no""#),
                html,
            );
            if let (Some(name), Some(raw)) = (bookmark, frame) {
                self.referer = current.url.clone();
                let url = parse_http_url(raw, Some(&current.url)).ok_or(Error::Protocol)?;
                if url
                    .host_str()
                    .is_some_and(|h| super::on_domain(h, self.host))
                    && !super::extension(url.path()).eq_ignore_ascii_case("mp4")
                {
                    let inner = self.fetch(url.as_str())?;
                    if inner.downloadable {
                        self.add(inner.url.as_str(), Some(format!("{}.mp4", decode(name))));
                    } else {
                        let src = first(
                            rx!(r#"<source src="([^"]+)" type="video/mp4""#),
                            &inner.body,
                        )
                        .ok_or(Error::Empty)?;
                        self.add(src, Some(format!("{}.mp4", decode(name))));
                    }
                } else {
                    self.add(url.as_str(), Some(format!("{}.mp4", decode(name))));
                }
            } else {
                let re = if current.url.path().contains("hentai-list-a-z") {
                    rx!(r#"<a href="([^"]+)">[^<]+</a>"#)
                } else {
                    rx!(r#"<a href="([^"]+)" rel="bookmark" title="[^"]+">"#)
                };
                for raw in values(re, html) {
                    if let Some(u) = parse_http_url(raw, Some(&current.url))
                        && super::site_host(&u) == Some(self.host)
                        && is_container(&u)
                        && seen.insert(u.clone())
                    {
                        queue.push_back(u);
                    }
                    if seen.len() >= self.options.max_pages {
                        break;
                    }
                }
            }
            if self.full() || n == self.options.max_pages {
                break;
            }
            let Some(url) = queue.pop_front() else { break };
            current = self.fetch(url.as_str())?;
        }
        Ok(())
    }
    pub(super) fn ilike(&mut self, html: &str, url: &Url) -> Result<(), Error> {
        let p = url.path().trim_end_matches('/');
        let book = p.starts_with("/manga/c/");
        let classic = p.starts_with("/allporn/comics/");
        let mut images = if classic {
            values(rx!(r#"img id="image-\d+" src="([^"]+)"#), html)
        } else if book {
            values(rx!(r#"id="image-\d+" data-src="([^"]+)"#), html)
        } else {
            let mut found = vec![];
            for re in [
                rx!(r#"/ImageObject" data-pswp-src="(https[^"]+)"#),
                rx!(r#"data-pswp-src="(https[^"]+)"#),
                rx!(r#"/ImageObject"[^>]*><a href="(https?://[^"]+)""#),
            ] {
                found = values(re, html);
                if !found.is_empty() {
                    break;
                }
            }
            found
        };
        if images.is_empty() {
            for link in crate::crawl::extract_href_urls(html, url) {
                if link != *url
                    && super::site_host(&link) == Some(self.host)
                    && is_container(&link)
                    && (!book
                        || (link.path().starts_with(&format!("{p}/"))
                            && link.path().trim_end_matches('/') != p))
                {
                    self.add(link.as_str(), None);
                }
            }
            if self.items.is_empty() {
                return Err(Error::NotFound);
            }
            return Ok(());
        }
        if book && let Some(extra) = first(rx!(r#"src="(https?://[^"]+)" id="image-0""#), html) {
            images.insert(0, extra);
        }
        let heading = if classic {
            first(rx!(r#""headline":\s*"([^"]+)"#), html)
        } else {
            title(html)
        };
        let fallback = if classic || book {
            last(p)
        } else {
            p.split('/').nth(1).ok_or(Error::Protocol)?
        };
        let name = heading.map_or_else(
            || fallback.replace('-', " "),
            |s| {
                s.trim_end_matches(" - Porn Comics | Ilike Comix")
                    .to_owned()
            },
        );
        self.package(&name);
        self.links(images);
        Ok(())
    }
}
