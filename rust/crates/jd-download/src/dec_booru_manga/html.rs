use super::{Api, Crawler, Error, Url, array, decode, field, json, query, rx};
use crate::crawl::{extract_href_urls, extract_plaintext_urls};
use scraper::{Html, Selector};

pub(super) fn heading(html: &str) -> Option<String> {
    let doc = Html::parse_document(html);
    for selector in [
        "#gn",
        "meta[property='og:title']",
        "meta[name='twitter:title']",
        "#info h1",
        ".info h1",
        "h1",
        "title",
    ] {
        if let Some(el) = doc.select(&Selector::parse(selector).ok()?).next() {
            let text = el
                .attr("content")
                .map_or_else(|| el.text().collect::<String>(), str::to_owned);
            if !text.trim().is_empty() {
                return Some(text.trim().to_owned());
            }
        }
    }
    None
}
fn parameter(root: &Url, key: &str, value: usize) -> Url {
    let mut url = root.clone();
    url.set_query(None);
    url.query_pairs_mut()
        .extend_pairs(root.query_pairs().filter(|(k, _)| k != key))
        .append_pair(key, &value.to_string());
    url
}
fn attrs(html: &str, selector: &str, name: &str) -> Vec<String> {
    let doc = Html::parse_document(html);
    let Ok(css) = Selector::parse(selector) else {
        return Vec::new();
    };
    doc.select(&css)
        .filter_map(|e| e.attr(name).map(str::to_owned))
        .collect()
}
impl<A: Api> Crawler<'_, A> {
    pub(super) fn html(&mut self) -> Result<(), Error> {
        let mut page = self.root.clone();
        self.title = query(&page, "tags");
        match self.host {
            "hentai-foundry.com" => {
                let user = page
                    .path()
                    .split('/')
                    .nth(2)
                    .ok_or(Error::InvalidUrl)?
                    .to_owned();
                if page.path().ends_with("/profile") {
                    for path in [
                        format!("/pictures/user/{user}"),
                        format!("/pictures/user/{user}/scraps"),
                        format!("/stories/user/{user}"),
                    ] {
                        self.add(&path);
                    }
                    return Ok(());
                }
                self.title = Some(user);
                page.set_query(Some("enterAgree=1&size=0"));
            }
            "rule34.paheal.net" => {
                self.title = page
                    .path()
                    .strip_prefix("/post/list/")
                    .and_then(|s| s.split('/').next())
                    .map(str::to_owned);
            }
            "viewcomics.co" | "viewcomics.me" | "viewcomics.org" | "azcomix.me" => {
                if matches!(self.host, "viewcomics.co" | "viewcomics.me") {
                    page.set_host(Some("azcomix.me"))
                        .map_err(|_| Error::InvalidUrl)?;
                }
                if rx!(r"/issue-\d+$").is_match(page.path()) {
                    page.set_path(&format!("{}/full", page.path()));
                }
            }
            _ => {}
        }
        let mut visited = std::collections::HashSet::new();
        for index in 1..=self.options.max_pages {
            if !visited.insert(page.clone()) {
                break;
            }
            let mut html = self.fetch(&page)?;
            if self.host == "hentairead.com"
                && let Some(url) = attrs(&html, "a.btn-read-now", "href").first()
            {
                page = page.join(url).map_err(|_| Error::Protocol)?;
                html = self.fetch(&page)?;
            }
            if self.title.is_none() {
                self.title = heading(&html);
            }
            let before = self.items.len();
            let next = self.parse_page(&html, index)?;
            if self.full() || before == self.items.len() {
                break;
            }
            let Some(url) = next else { break };
            page = url;
        }
        Ok(())
    }
    fn parse_page(&mut self, html: &str, index: usize) -> Result<Option<Url>, Error> {
        let mut next = None;
        match self.host {
            "danbooru.donmai.us" | "gelbooru.com" | "booru.org" | "safebooru.org" | "tbib.org"
            | "xbooru.com" | "rule34.xxx" => return Ok(self.posts(html, index)),
            "e-hentai.org" | "exhentai.org" => {
                let key = self
                    .root
                    .path()
                    .split('/')
                    .nth(2)
                    .ok_or(Error::InvalidUrl)?
                    .to_owned();
                for m in rx!(r#"((?:https?://(?:e-hentai|exhentai)\.org)?/s/[a-z0-9]+/(\d+)-\d+)"#)
                    .captures_iter(html)
                {
                    if m[2] == key {
                        self.add(&m[1]);
                    }
                }
                if let Some(m) = rx!(r"imagelist\s*=\s*(\[.*?\])").captures(html) {
                    for i in 1..=array(&json(&m[1])?).len().min(self.options.max_items) {
                        self.add(&format!("{}#page{i}", self.root));
                    }
                }
                if rx!(r"[?&]p=(\d+)")
                    .captures_iter(html)
                    .any(|m| m[1].parse::<usize>().is_ok_and(|n| n >= index))
                {
                    next = Some(parameter(&self.root, "p", index));
                }
            }
            "rule34.paheal.net" => {
                let pattern = rx!(
                    r#"["'](https?://[^/"']+\.(?:paheal\.net/_images|paheal-cdn\.net)/[^"'<> ]+)["']"#
                );
                for m in pattern.captures_iter(html) {
                    self.add(&m[1]);
                }
                if self.items.is_empty() {
                    self.collect(html, "br + a", "href");
                }
            }
            "webtoons.com" => return self.webtoon(html, index),
            "hentai-foundry.com" => self.collect(html, ".thumb_square a, a.thumb_square", "href"),
            "hitomila.to" => {
                for thumb in attrs(html, "[data-src*='/galleries/']", "data-src") {
                    let full = rx!(r"(\d)t(\.[a-z]+)$").replace_all(&thumb, "$1$2");
                    self.add(&full);
                }
            }
            "hentairead.com" | "hentai2read.com" => self.reader(html)?,
            "open3dlab.com" | "sfmlab.com" | "smutba.se" => {
                self.projects(html);
                if self.root.path().starts_with("/user/")
                    && html.contains(&format!("{}?page={}", self.root.path(), index + 1))
                {
                    next = Some(parameter(&self.root, "page", index + 1));
                }
            }
            "getcomics.org" | "getcomics.info" => self.comics(html),
            _ => {
                self.collect(html, "a.ch-name", "href");
                self.collect(html, "img[alt*='Page ']", "src");
            }
        }
        if next.is_none() {
            next = attrs(html, "a[rel=next], .next a, a.next", "href")
                .first()
                .and_then(|u| self.root.join(u).ok())
                .or_else(|| {
                    rx!(r#"href=["']([^"']+)["'][^>]*>\s*Next\s*</a>"#)
                        .captures(html)
                        .and_then(|m| self.root.join(&decode(&m[1])).ok())
                });
        }
        Ok(next)
    }
    fn collect(&mut self, html: &str, css: &str, attr: &str) {
        for url in attrs(html, css, attr) {
            self.add(&url);
            if self.full() {
                break;
            }
        }
    }
    fn posts(&mut self, html: &str, index: usize) -> Option<Url> {
        if query(&self.root, "s").as_deref() == Some("view") {
            let pattern = rx!(
                r"'domain'\s*:\s*'([^']+)'.*?'dir'\s*:\s*(\d+).*?'img'\s*:\s*'([^']+)'.*?'base_dir'\s*:\s*'([^']+)'"
            );
            if let Some(m) = pattern.captures(html) {
                self.add(&format!("{}/{}/{}/{}", &m[1], &m[4], &m[2], &m[3]));
            } else {
                self.collect(html, "img#image, source", "src");
            }
            return None;
        }
        let dan = self.host == "danbooru.donmai.us";
        let before = self.items.len();
        let pattern = if dan {
            rx!(r#"id=["']post_(\d+)["']"#)
        } else {
            rx!(r#"id=["'][sp](\d+)["']"#)
        };
        for m in pattern.captures_iter(html) {
            let path = if dan {
                format!("/posts/{}", &m[1])
            } else {
                format!("index.php?page=post&s=view&id={}", &m[1])
            };
            self.add(&path);
            if self.full() {
                return None;
            }
        }
        if before == self.items.len() && !dan {
            for m in rx!(r"page=post&(?:amp;)?s=view&(?:amp;)?id=(\d+)").captures_iter(html) {
                self.add(&format!("index.php?page=post&s=view&id={}", &m[1]));
            }
        }
        let count = self.items.len() - before;
        if dan {
            return (count >= 15 || html.contains("rel=\"next\""))
                .then(|| parameter(&self.root, "page", index + 1));
        }
        let current = before.saturating_add(
            query(&self.root, "pid")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0usize),
        );
        let limit = match self.host {
            "gelbooru.com" | "xbooru.com" => 42,
            "rule34.xxx" => usize::MAX,
            _ => 20,
        };
        let offset = rx!(r"pid=(\d+)")
            .captures_iter(html)
            .filter_map(|m| m[1].parse::<usize>().ok())
            .filter(|&n| n > current)
            .min()
            .or_else(|| (count >= limit).then_some(current.saturating_add(count)))?;
        Some(parameter(&self.root, "pid", offset))
    }
    fn webtoon(&mut self, html: &str, index: usize) -> Result<Option<Url>, Error> {
        if self
            .title
            .as_ref()
            .is_some_and(|t| t.to_lowercase().replace(' ', "").contains("(locked)"))
        {
            return Err(Error::AccountRequired);
        }
        if self.root.path().ends_with("/viewer") {
            self.collect(html, "._images", "data-url");
            for (index, entry) in self.items.iter_mut().enumerate() {
                let leaf = entry
                    .url
                    .path_segments()
                    .and_then(|mut parts| parts.next_back())
                    .unwrap_or(".jpg");
                entry.name =
                    crate::hostweb::text::safe_component(&format!("{:04}_{leaf}", index + 1));
            }
            return Ok(None);
        }
        for url in extract_href_urls(html, &self.root) {
            if url.path().ends_with("/viewer")
                && query(&url, "title_no") == query(&self.root, "title_no")
                && query(&url, "episode_no").is_some()
            {
                self.add(url.as_str());
            }
        }
        Ok(html
            .contains(&format!("page={}", index + 1))
            .then(|| parameter(&self.root, "page", index + 1)))
    }
    fn reader(&mut self, html: &str) -> Result<(), Error> {
        if self.host == "hentai2read.com" && !self.root.path().trim_matches('/').contains('/') {
            let slug = self.root.path().trim_end_matches('/').to_owned();
            for m in rx!(r"(/[a-z0-9_-]+/\d+)").find_iter(html) {
                if m.as_str().starts_with(&slug) {
                    self.add(m.as_str());
                }
            }
            return Ok(());
        }
        if self.host == "hentai2read.com" {
            if let Some((slug, chapter)) = self.root.path().trim_matches('/').split_once('/') {
                let mut series = String::new();
                for word in slug.split(['-', '_']) {
                    let mut chars = word.chars();
                    if let Some(first) = chars.next() {
                        series.push(first.to_ascii_uppercase());
                        series.push_str(chars.as_str());
                    }
                }
                self.title = Some(format!("{series} - Chapter {chapter}"));
            }
        } else {
            self.title = self
                .title
                .as_deref()
                .map(|s| {
                    s.trim_start_matches("Reading ")
                        .split(" - ")
                        .next()
                        .unwrap_or_default()
                        .to_owned()
                })
                .or_else(|| {
                    self.root
                        .path()
                        .trim_matches('/')
                        .rsplit('/')
                        .next()
                        .map(|s| s.replace('-', " "))
                });
        }
        let pattern = rx!(
            r#"(?:chapter_preloaded_images|rff_imageList|wpm_mng_rdr_img_lst|['"]images['"])\s*[:=]\s*(\[.*?\])"#
        );
        if let Some(m) = pattern.captures(html) {
            let values = json(&m[1]).or_else(|_| json(&m[1].replace('\'', "\"")))?;
            for value in array(&values).iter().take(self.options.max_items) {
                if let Some(url) = field(value).or_else(|| field(&value["src"])) {
                    if self.host == "hentai2read.com"
                        && url.starts_with('/')
                        && !url.starts_with("//")
                    {
                        self.add(&format!("https://static.hentaicdn.com/hentai{url}"));
                    } else {
                        self.add(url);
                    }
                }
            }
        }
        Ok(())
    }
    fn projects(&mut self, html: &str) {
        if self.root.path().starts_with("/user/") {
            self.title = rx!(r#"profilename="([^"]+)""#)
                .captures(html)
                .map(|m| decode(&m[1]))
                .or_else(|| heading(html));
            self.collect(html, "a[href*='/project/']", "href");
        } else {
            if let Some(m) = rx!(r#""name"\s*:\s*"([^"]+)""#).captures(html) {
                self.title = Some(decode(&m[1]));
            }
            let pattern = rx!(
                r#"((?:https?://[^/"' ]+)?/project/(?:mirror/download/[a-f0-9-]+|file/download/\d+/\w+)/?)"#
            );
            for m in pattern.find_iter(html) {
                self.add(m.as_str());
            }
            if let Some(m) = rx!(r#""image"\s*:\s*"(https?://[^"]+)""#).captures(html) {
                self.add(&m[1]);
            }
            for m in rx!(r#""(https?://[^/"]+/content/content/[^/"]+/user_uploads/[^"]+)""#)
                .captures_iter(html)
            {
                self.add(&m[1]);
            }
        }
    }
    fn comics(&mut self, html: &str) {
        if self.root.path().starts_with("/share/uploads/") {
            for url in extract_plaintext_urls(html, None) {
                self.add(url.as_str());
            }
            return;
        }
        let pattern = rx!(
            r#"class=["']post-contents["'][^>]*>(.*?)(?:<strong>\s*(?:Screenshots|Notes)|</section>)"#
        );
        let section = pattern.captures(html);
        let body = section.as_ref().map_or(html, |m| &m[1]);
        for url in extract_href_urls(body, &self.root) {
            if !rx!(r"imgur\.com|windsplay\.com|/contact|/sitemap|/how-to-download|\.js$")
                .is_match(url.as_str())
                && (section.is_some() || url.host_str() != self.root.host_str())
            {
                self.add(url.as_str());
            }
        }
        self.collect(
            html,
            ".post-title a,a.page-numbers,a.pagination-button",
            "href",
        );
    }
}
