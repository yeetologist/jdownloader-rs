use super::{Error, Gallery, Url, first, join, leaf, links::query, rx};
use crate::{
    crawl::extract_href_urls,
    hostweb::text::{Pattern, size},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use scraper::{Html, Selector};

fn matches<'a>(re: &'a Pattern, b: &'a str) -> impl Iterator<Item = &'a str> {
    re.captures_iter(b)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
}

fn heading(b: &str) -> Option<&str> {
    first(rx!(r"<h1[^>]*>\s*([^<]+)"), b)
}
fn title(b: &str) -> Option<&str> {
    first(rx!(r"<title>\s*([^<]+)"), b)
}
fn select(css: &str) -> Result<Selector, Error> {
    Selector::parse(css).map_err(|_| Error::Protocol)
}

impl Gallery<'_> {
    fn start(&mut self) -> Result<Url, Error> {
        let mut u = self.root.clone();
        match self.host {
            "pimpandhost.com" => u.set_query(Some("page=1&per-page=100")),
            "imagebam.com" => self.web.seed_domain(self.host, "nsfw_inter", "1"),
            "imagetwist.com" => {
                let mut parts = self.root.path_segments().ok_or(Error::InvalidUrl)?.skip(1);
                let user = parts
                    .next()
                    .map(str::to_owned)
                    .or_else(|| query(&u, "usr_login"))
                    .ok_or(Error::InvalidUrl)?;
                let id = parts
                    .next()
                    .map(str::to_owned)
                    .or_else(|| query(&u, "fld_id"))
                    .ok_or(Error::InvalidUrl)?;
                let count = query(&u, "per_page").filter(|s| rx!(r"^\d{2,3}$").is_match(s));
                u.set_path("/");
                u.query_pairs_mut()
                    .clear()
                    .append_pair("fld_id", &id)
                    .append_pair("per_page", count.as_deref().unwrap_or("40"))
                    .append_pair("op", "user_public")
                    .append_pair("usr_login", &user);
            }
            _ => (),
        }
        Ok(u)
    }

    pub(super) fn html(&mut self) -> Result<(), Error> {
        let mut url = self.start()?;
        let mut last = 0;
        for number in 1..=self.pages {
            let mut page = self.get(&url)?;
            if self.host == "imagebam.com"
                && page.body.contains("Continue to your image")
                && !self.done()
            {
                self.web.seed_domain(self.host, "sfw_inter", "1");
                page = self.get(&page.url)?;
            }
            let base = &page.url;
            let b = &page.body;
            if page.downloadable {
                self.add(base, base.as_str(), None, None, false);
                break;
            }
            if b.contains("Picture doesn't exist")
                || b.contains("The image has been deleted")
                || b.contains("Image not found")
                || b.contains("Album is private, removed")
            {
                return Err(Error::NotFound);
            }
            if b.contains("Regional Access Notice") || b.contains("Pixhost is unavailable in") {
                return Err(Error::Restricted);
            }
            let before = self.items.len();
            match self.host {
                "erome.com" => self.erome(base, b)?,
                "turbo.cr" => self.saint(base, b),
                "imagebam.com" => self.bam(base, b),
                "imgbox.com" => self.imgbox(base, b),
                "pixhost.cc" => self.pixhost(base, b),
                "imagetwist.com" | "imx.to" | "turboimagehost.com" => self.images(base, b),
                "pimpandhost.com" => self.pimp(base, b),
                "up2img.com" => self.up(base, b),
                "commons.wikimedia.org" => self.commons(base, b),
                "wallpaperscraft.com" => self.wallpaper(base, b),
                "pixabay.com" => self.pixabay(base, b),
                "imgdrive.net" | "imgadult.com" | "imgwallet.com" | "imgtaxi.com"
                | "acidimg.cc" => self.imgshot(base, b),
                _ => return self.simple(base, b),
            }
            let found = self.items.len() - before;
            if self.done() || found == 0 {
                break;
            }
            if number == 1 {
                let re = match self.host {
                    "up2img.com" => rx!(r"page-(\d+)\.html"),
                    "commons.wikimedia.org" => rx!(r"out of ([\d,]+) total"),
                    _ => rx!(r"\bp=(\d+)"),
                };
                last = matches(re, b)
                    .filter_map(|s| s.replace(',', "").parse::<usize>().ok())
                    .max()
                    .unwrap_or_default();
            }
            let Some(next) = self.next(base, b, number, last, found) else {
                break;
            };
            url = next;
        }
        Ok(())
    }

    fn next(&self, base: &Url, b: &str, n: usize, last: usize, found: usize) -> Option<Url> {
        let next = n.checked_add(1)?;
        let path = match self.host {
            "erome.com" if !self.root.path().starts_with("/a/") && self.root.query().is_none() => {
                let raw = format!("{}?page={next}", self.root.path().trim_end_matches('/'));
                b.contains(&raw).then_some(raw)?
            }
            "pimpandhost.com" if found >= 100 => format!("?page={next}&per-page=100"),
            "up2img.com" if n < last => format!("page-{next}.html"),
            "imgdrive.net" | "imgadult.com" | "imgwallet.com" | "imgtaxi.com" | "acidimg.cc"
                if self.root.query().is_none() && n <= last =>
            {
                format!("?p={n}")
            }
            "turboimagehost.com" => {
                first(rx!(r#"label=["']Next["']\s*href=["'](\?p=\d+)"#), b)?.to_owned()
            }
            "commons.wikimedia.org" if found >= 200 && self.items.len() < last => {
                let mut u = base.join("/w/index.php").ok()?;
                u.query_pairs_mut()
                    .append_pair("title", self.root.path().strip_prefix("/wiki/")?)
                    .append_pair("filefrom", self.items.last()?.name.as_deref()?);
                return Some(u);
            }
            "imagetwist.com" | "imagebam.com" | "imx.to" => {
                let href = matches(rx!(r#"["']([/?][^"'<>]*?page=\d+)["']"#), b)
                    .find(|s| s.ends_with(&format!("page={next}")) && !s.starts_with("//"))?;
                href.to_owned()
            }
            _ => return None,
        };
        base.join(&super::decode(&path))
            .ok()
            .filter(|u| u.origin() == base.origin())
    }

    fn erome(&mut self, base: &Url, b: &str) -> Result<(), Error> {
        if !base.path().starts_with("/a/") {
            for path in matches(rx!(r"(/a/[a-z0-9]+)"), b) {
                self.add(base, path, None, None, false);
            }
            return Ok(());
        }
        let id = leaf(base);
        let uploader = first(rx!(r#"id=["']user_name["'][^>]*>([^<]+)"#), b);
        let name = first(
            rx!(r#"property=["']og:title["']\s+content=["']([^"']+)"#),
            b,
        )
        .or_else(|| heading(b));
        self.title(&match (uploader, name) {
            (Some(user), Some(t)) => format!("{} - {id} - {}", user.trim(), t.trim()),
            (_, Some(t)) => format!("{id} - {t}"),
            _ => id.to_owned(),
        });
        let doc = Html::parse_document(b);
        let image = select(".img[data-src]")?;
        let video = select("source[src]")?;
        let poster = select("[poster]")?;
        for group in doc.select(&select(".media-group")?) {
            if let Some(raw) = group.select(&image).next().and_then(|e| e.attr("data-src")) {
                self.add(base, raw, None, None, true);
            } else if let Some(src) = group
                .select(&video)
                .find(|e| e.attr("type").is_none_or(|s| s == "video/mp4"))
                .and_then(|e| e.attr("src"))
            {
                self.add(base, src, None, None, true);
                if let Some(raw) = group.select(&poster).next().and_then(|e| e.attr("poster")) {
                    self.add(base, raw, None, None, true);
                }
            }
        }
        Ok(())
    }

    fn bam(&mut self, base: &Url, b: &str) {
        let id = leaf(base);
        let image = if base.path().starts_with("/image/") {
            first(
                rx!(r#"["'](https?://\d+\.imagebam\.com/download/[^"'<>]+)"#),
                b,
            )
            .or_else(|| {
                first(
                    rx!(r#"["'](https?://images\d+\.imagebam\.com/[^"'<>]+\.(?:jpe?g|png))"#),
                    b,
                )
            })
        } else {
            first(
                rx!(r#"class=["']image-loader["'][^>]*>\s*<img src=["']([^"']+)"#),
                b,
            )
        };
        if let Some(raw) = image {
            let name = first(rx!(r#"\?full=1["'][^>]*title=["']([^"']+)"#), b);
            let bytes = first(rx!(r"&bull;\s*([\d.]+\s*[a-z]+)"), b).and_then(|s| size(s, None));
            self.add(base, raw, name, bytes, false);
            return;
        }
        if let Some(t) = first(rx!(r#"id=["']gallery-name["'][^>]*>([^<]+)"#), b) {
            self.title(&format!("{id} - {t}"));
        } else {
            self.title(id);
        }
        for path in matches(rx!(r"(/(?:view|image)/[a-z0-9]+)"), b) {
            if !path.ends_with(&format!("/{id}")) {
                self.add(base, path, None, None, false);
            }
        }
    }

    fn imgbox(&mut self, base: &Url, b: &str) {
        if base.path().starts_with("/g/") {
            let fallback = format!("imgbox.com gallery {}", leaf(base));
            self.title(
                &rx!(r"\s*-\s*\d+ images(?:\s+images)?$")
                    .replace_all(heading(b).unwrap_or(&fallback), ""),
            );
            for c in
                rx!(r#"<a\s+href=["']/([a-z0-9]+)["']>\s*<img\s+alt=["']([^"']*)"#).captures_iter(b)
            {
                if c[2].starts_with(&c[1]) {
                    self.add(
                        base,
                        &format!("http://imgbox.com/{}", &c[1]),
                        None,
                        None,
                        false,
                    );
                }
            }
        } else if let Some(raw) = first(
            rx!(r#"["'](https?://[a-z0-9-]+\.imgbox\.com/[^"'<>]+)["']"#),
            b,
        ) {
            self.add(
                base,
                raw,
                first(
                    rx!(r#"image-container[^>]*>\s*<[^>]*title=["']([^"']+)"#),
                    b,
                ),
                None,
                false,
            );
        }
    }

    fn pixhost(&mut self, base: &Url, b: &str) {
        self.title(first(rx!(r"<h2>\s*([^<]+)"), b).unwrap_or_else(|| leaf(base)));
        for url in extract_href_urls(b, base) {
            if url.host_str().is_some_and(|h| {
                ["pixhost.cc", "pixhost.to", "pixho.st", "workingproxy.link"]
                    .iter()
                    .any(|d| super::on_domain(h, d))
            }) && rx!(r"^/(?:show|thumbs|images)/\d+/\d+_").is_match(url.path())
            {
                let raw = url.as_str().split("%5D%5Bimg").next().unwrap_or_default();
                self.add(base, raw, None, None, false);
            }
        }
    }

    fn images(&mut self, base: &Url, b: &str) {
        match self.host {
            "imagetwist.com" => {
                let fallback = self
                    .root
                    .path_segments()
                    .and_then(|mut s| s.nth(3))
                    .map(str::to_owned)
                    .or_else(|| query(base, "fld_id"))
                    .unwrap_or_default();
                self.title(
                    first(rx!(r#"page_main_title["'][^>]*>([^<]+)"#), b).unwrap_or(&fallback),
                );
                for id in matches(rx!(r"imagetwist\.com/((?-i:[a-z0-9]{12}))"), b) {
                    self.add(
                        base,
                        &format!("/{id}"),
                        Some(&format!("{id}.jpg")),
                        None,
                        false,
                    );
                }
            }
            "imx.to" => {
                let name = first(rx!(r#"class=["']gal-title["'][^>]*>\s*([^<]+)"#), b)
                    .or_else(|| title(b))
                    .unwrap_or_else(|| leaf(base));
                self.title(&rx!(r"(?:\s*–\s*)?IMX\.to(?:\s*–\s*)?").replace_all(name, ""));
                for c in
                    rx!(r#"(?:imx\.to|["'])(/i/[a-z0-9]+)(?:["'][^>]*?title\s*=\s*["']([^"']+))?"#)
                        .captures_iter(b)
                {
                    let filename = c
                        .get(2)
                        .map_or_else(|| c[1].trim_start_matches("/i/"), |m| m.as_str());
                    let name = if filename.to_ascii_lowercase().ends_with(".jpg") {
                        filename.to_owned()
                    } else {
                        format!("{filename}.jpg")
                    };
                    self.add(base, &c[1], Some(&name), None, false);
                }
            }
            _ if base.path().starts_with("/album/") => {
                self.title(
                    heading(b)
                        .or_else(|| first(rx!(r"/album/(\d+)"), base.path()))
                        .unwrap_or_default(),
                );
                for path in matches(rx!(r#"(/p/\d+/[^/"'<>]+?\.html)"#), b) {
                    self.add(base, path, None, None, false);
                }
            }
            _ => {
                if let Some(raw) = first(
                    rx!(r#"["'](https?://s\d+d\d+\.[^/]+/sp/[a-z0-9]+/[^"']+)"#),
                    b,
                ) {
                    self.add(
                        base,
                        raw,
                        leaf(base).strip_suffix(".html"),
                        first(rx!(r"File size: ([^<]+)"), b).and_then(|s| size(s, None)),
                        false,
                    );
                }
            }
        }
    }

    fn pimp(&mut self, base: &Url, b: &str) {
        self.title(
            first(rx!(r#"album-name["'][^>]*>\s*<span>([^<]+)"#), b).unwrap_or_else(|| leaf(base)),
        );
        let mut names = matches(rx!(r#"data-filename=["']([^"']+)"#), b);
        let mut sizes = matches(rx!(r#"data-size=["'](\d+)"#), b);
        for path in matches(rx!(r#"(/image/\d+)["']"#), b) {
            self.add(
                base,
                path,
                names.next(),
                sizes.next().and_then(|s| s.parse().ok()),
                false,
            );
        }
    }

    fn up(&mut self, base: &Url, b: &str) {
        self.title(title(b).unwrap_or(&leaf(base).replace('-', " ")));
        for path in matches(rx!(r#"(viewimage/(?:[^/"'<>]+/){3}[^/"'<>]+\.html)"#), b) {
            let name = path
                .rsplit('/')
                .next()
                .and_then(|s| s.strip_suffix(".html"))
                .and_then(|s| STANDARD.decode(s).ok())
                .and_then(|v| String::from_utf8(v).ok())
                .map(|s| format!("{s}.up2img.com.jpg"));
            self.add(base, path, name.as_deref(), None, false);
        }
    }

    fn imgshot(&mut self, base: &Url, b: &str) {
        self.title(heading(b).unwrap_or(&leaf(base).trim_end_matches(".html").replace('-', " - ")));
        for block in matches(rx!(r#"(<div class=["']all_images["'].*?</a>)"#), b) {
            if let Some(path) = first(rx!(r"(/img-[a-z0-9]+\.html)"), block) {
                self.add(
                    base,
                    path,
                    first(rx!(r#"/images/small/([^"'<>]+)"#), block),
                    None,
                    false,
                );
            }
        }
    }

    fn commons(&mut self, base: &Url, b: &str) {
        let user = self
            .root
            .path()
            .rsplit(':')
            .next()
            .unwrap_or_default()
            .to_owned();
        self.title(&user);
        for block in matches(rx!(r#"(<li class=["']gallerybox["'].*?</li>)"#), b) {
            if let Some(path) = first(rx!(r#"["'](/wiki/File:[^"']+)"#), block) {
                self.add(
                    base,
                    path,
                    first(rx!(r#"title=["']File:([^"']+)"#), block),
                    first(rx!(r"([\d.]+ (?:KB|MB))"), block).and_then(|s| size(s, None)),
                    false,
                );
            }
        }
    }

    fn wallpaper(&mut self, base: &Url, b: &str) {
        if let Some(t) = heading(b) {
            self.title(&rx!(r"^Download\s*").replace_all(t, ""));
        }
        let Some(raw) = first(rx!(r#"wallpaper__image["']\s+src=["']([^"']+)"#), b) else {
            return;
        };
        let Some(original) = first(rx!(r"(\d+x\d+)\.[a-z]+$"), raw) else {
            return;
        };
        let all: Vec<_> = matches(rx!(r#"href=["']/download/[^/]+/(\d+x\d+)"#), b).collect();
        let wanted = [
            Some(leaf(base)),
            first(rx!(r"Original Resolution\s*:\s*(?:<a [^>]*>)?(\d+x\d+)"), b),
        ]
        .into_iter()
        .flatten()
        .find(|r| all.contains(r));
        for res in all {
            if wanted.is_none_or(|r| r == res) {
                let path = raw.replacen(original, res, 1);
                self.add(base, &path, path.rsplit('/').next(), None, true);
            }
        }
    }

    fn pixabay(&mut self, base: &Url, b: &str) {
        let raw = if base.path().starts_with("/videos/") {
            first(rx!(r#""contentUrl"\s*:\s*"([^"]+)"#), b)
        } else {
            first(
                rx!(r#"<a href=["']([^"']+)["'][^>]*class=["']audio-download download-button"#),
                b,
            )
        };
        if let Some(raw) = raw {
            self.add(base, &raw.replace("\\/", "/"), None, None, false);
        }
    }

    fn simple(&mut self, base: &Url, b: &str) -> Result<(), Error> {
        if base.path().starts_with("/models/")
            || base.path().starts_with("/pornstars/")
            || base.path() == "/"
        {
            for url in extract_href_urls(b, base) {
                if self.done() {
                    break;
                }
                if super::site_host(&url) == Some(self.host)
                    && ["/gallery/", "/galleries/", "/pics/"]
                        .iter()
                        .any(|p| url.path().starts_with(p))
                {
                    let page = self.get(&super::canonical(&url).ok_or(Error::InvalidUrl)?)?;
                    self.package = None;
                    if page.downloadable {
                        self.add(&page.url, page.url.as_str(), None, None, false);
                    } else {
                        self.jpgs(&page.url, &page.body);
                    }
                }
            }
            self.package = None;
        } else {
            self.jpgs(base, b);
        }
        Ok(())
    }

    fn jpgs(&mut self, base: &Url, b: &str) {
        if let Some(t) = title(b) {
            if let Some(id) = first(rx!(r"(\d+)"), base.as_str()).filter(|id| !t.contains(id)) {
                self.title(&format!("{t} {id}"));
            } else {
                self.title(t);
            }
        }
        let mut seen = std::collections::HashSet::new();
        let urls: Vec<_> = matches(rx!(r#"href\s*=\s*["']([^"']+\.jpg/?)["']"#), b)
            .filter_map(|s| join(base, s).ok())
            .filter(|u| seen.insert(u.clone()))
            .collect();
        let width = urls.len().to_string().len();
        for (i, url) in urls.iter().enumerate() {
            self.add(
                base,
                url.as_str(),
                Some(&format!("image_{:0width$}.jpg", i + 1)),
                None,
                false,
            );
        }
    }
}
