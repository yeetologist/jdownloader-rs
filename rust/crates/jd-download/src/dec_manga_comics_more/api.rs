use super::{Api, Crawler, Error, decode, digits, extension, first, last, rx, title, values};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::Value;
pub(super) fn json(s: &str) -> Result<Value, Error> {
    serde_json::from_str(s).map_err(|_| Error::Protocol)
}
pub(super) fn field(v: &Value) -> Result<&str, Error> {
    v.as_str().filter(|s| !s.is_empty()).ok_or(Error::Protocol)
}
impl<A: Api> Crawler<'_, A> {
    pub(super) fn genshin(&mut self) -> Result<(), Error> {
        let id = last(self.root.path());
        let body=self.fetch(&format!("https://sg-public-api-static.hoyoverse.com/content_v2_user/app/a1b1f9d3315447cc/getContent?iAppId=32&iInfoId={id}&sLangKey=en-us&iAround=0"))?;
        let obj = json(&body.body)?;
        if obj["retcode"].as_i64().ok_or(Error::Protocol)? != 0 {
            return Err(Error::NotFound);
        }
        let data = &obj["data"];
        self.package(field(&data["sTitle"])?);
        let pages = json(field(&data["sExt"])?)?;
        let channel = &data["sChanId"][0];
        let key = format!(
            "{}_0",
            channel
                .as_str()
                .map_or_else(|| channel.to_string(), str::to_owned)
        );
        for page in pages[key].as_array().ok_or(Error::Protocol)? {
            if self.full() {
                break;
            }
            let url = field(&page["url"])?;
            if !url.starts_with("http") {
                return Err(Error::Protocol);
            }
            self.add(url, Some(field(&page["name"])?.to_owned()));
        }
        Ok(())
    }
    pub(super) fn walker(&mut self, html: &str) -> Result<(), Error> {
        let name = first(
            rx!(r"<title>([^<]+)\s+-\s+無料コミック\s+ComicWalker"),
            html,
        );
        if self.root.path().starts_with("/contents/") {
            if let Some(t) = name {
                self.package(t);
            }
            self.links(values(
                rx!(r#"<a[^>]+href\s*=\s*["']([^"']*/viewer/[^"']+)"#),
                html,
            ));
            return Ok(());
        }
        let base = first(
            rx!(r#"data-api-endpoint-urls?\s*=\s*'\{"nc":"(https?://[^"]+)"#),
            html,
        )
        .ok_or(Error::Protocol)?;
        let id = first(rx!(r#""episode_id"\s*:\s*"?([\w-]+)"#), html).ok_or(Error::Protocol)?;
        let t = name.map_or(id, |t| t);
        self.package(t);
        let page = self.fetch(&format!("{base}/api/v1/comicwalker/episodes/{id}/frames"))?;
        let body = page.body.replace("\\/", "/");
        let urls = values(rx!(r#""source_url"\s*:\s*"([^"]+)"#), &body);
        self.images(
            &urls,
            &format!("{}_", decode(t)),
            urls.first().map(|u| extension(u)),
        );
        Ok(())
    }
    pub(super) fn reader(&mut self, html: &str) -> Result<(), Error> {
        if !self.root.path().starts_with("/read/") {
            let id = first(rx!(r"-(\d+)/?$"), self.root.path())
                .ok_or(Error::Protocol)?
                .to_owned();
            for url in crate::crawl::extract_href_urls(html, &self.root) {
                if url.path().starts_with("/read/")
                    && super::site_host(&url) == Some(self.host)
                    && super::is_container(&url)
                    && url.path().contains(&format!("-{id}/"))
                {
                    self.add(url.as_str(), None);
                }
            }
            return Ok(());
        }
        let id = first(rx!(r#"data-reading-id=["'](\d+)"#), html).ok_or(Error::Protocol)?;
        let page = self.fetch(&format!(
            "/ajax/image/list/chap/{id}?mode=vertical&quality=high&hozPageSize=1"
        ))?;
        let data = json(&page.body)?;
        if data["status"] != true {
            return Err(Error::NotFound);
        }
        let urls = values(
            rx!(r#"data-url=["'](https?://[^"']+)"#),
            field(&data["html"])?,
        );
        let mut prefix = String::new();
        if let Some(t) = title(html) {
            self.package(t);
            prefix = format!("{}_", decode(t.trim()));
        }
        self.images(&urls, &prefix, None);
        Ok(())
    }
    pub(super) fn kakalot(&mut self, html: &str) -> Result<(), Error> {
        if html.contains("panel-not-found") {
            return Err(Error::NotFound);
        }
        let path = self.root.path().to_owned();
        let Some(ch) = first(rx!(r"/chapter[-_]([\d.-]+)$"), &path) else {
            let slug = first(rx!(r"/manga[-/]([^/]+)"), &path).ok_or(Error::Protocol)?;
            return self.chapters(slug);
        };
        let number = ch.replace('-', ".");
        let slug = first(rx!(r"/(?:manga[-/]|chapter/)([^/]+)"), &path).ok_or(Error::Protocol)?;
        let crumb = first(
            rx!(r#"class="(?:panel-)?breadcrumb[^"]*">(.*?)<div[^>]+class="panel"#),
            html,
        )
        .map_or("", |s| s);
        let name = first(rx!(r#"<a[^>]+/manga[-/][^>]*title="([^"]+)"#), crumb)
            .or_else(|| first(rx!(r"<title>\s*([^<]+)\s+(?:Ch\.|Chapter)"), html))
            .or_else(|| first(rx!(r#"<a[^>]+title="([^"]+)"#), crumb))
            .map_or_else(|| slug.replace('-', " "), |s| decode(s.trim()));
        let chapter = first(rx!(r#"<a[^>]+/chapter[-_][^>]*title="([^"]+)"#), crumb)
            .or_else(|| {
                first(
                    rx!(r#"<a[^>]+/chapter[-_][^>]*>\s*<span[^>]*"name"[^>]*>\s*([^<]+)"#),
                    crumb,
                )
            })
            .map_or_else(|| format!("Chapter_{number}"), decode);
        self.package(&format!("{name} Chapter {number}"));
        let urls = if path.starts_with("/manga/") {
            self.referer = self.root.join("/").map_err(|_| Error::Protocol)?;
            values(
                rx!(r#"src=['"](https://[^'"]+)['"][^>]*loading=['"]lazy['"]"#),
                html,
            )
        } else {
            let block =
                first(rx!(r#"container-chapter-reader["']>(.*?)</div>"#), html).map_or(html, |s| s);
            values(rx!(r#"<img\s+src=["'](https?://[^"']+)"#), block)
        };
        let width = digits(urls.len());
        for raw in urls {
            if self.full() {
                break;
            }
            let url = super::parse_http_url(raw, None).ok_or(Error::Protocol)?;
            let real = if let Some((_, encoded)) = url.query_pairs().find(|(k, _)| k == "url_img") {
                String::from_utf8(
                    STANDARD
                        .decode(encoded.replace(' ', "+"))
                        .map_err(|_| Error::Protocol)?,
                )
                .map_err(|_| Error::Protocol)?
            } else {
                url.into()
            };
            let filename = format!(
                "{name}_{chapter}-Page_{:0width$}.{}",
                self.items.len() + 1,
                extension(&real)
            );
            self.add(&real, Some(filename));
        }
        Ok(())
    }
    fn chapters(&mut self, slug: &str) -> Result<(), Error> {
        let mut offset = 0;
        for _ in 0..self.options.max_pages {
            let page = self.fetch(&format!(
                "/api/manga/{slug}/chapters?limit=50&offset={offset}"
            ))?;
            let obj = json(&page.body)?;
            if obj["success"] != true {
                return Err(Error::Protocol);
            }
            let data = &obj["data"];
            let chapters = data["chapters"].as_array().ok_or(Error::Protocol)?;
            let before = self.items.len();
            for ch in chapters {
                let part = field(&ch["chapter_slug"])?;
                self.add(&format!("/manga/{slug}/{part}"), None);
                if self.full() {
                    return Ok(());
                }
            }
            if self.items.len() == before || data["pagination"]["has_more"] != true {
                break;
            }
            offset += chapters.len();
        }
        Ok(())
    }
}
