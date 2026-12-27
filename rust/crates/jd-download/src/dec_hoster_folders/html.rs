use super::{
    Entry, Error, Folder, HashSet, Method, Page, Url, Web, decode, endpoint, family, first, get,
    is_container, json_body, number, on_domain, parse_http_url, required, rx, selected, size,
};
use crate::hostweb::text::Pattern;

fn column<'a>(re: &'a Pattern, body: &'a str) -> Vec<&'a str> {
    re.captures_iter(body)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
        .collect()
}
fn clean(s: &str) -> String {
    decode(s.trim())
}
fn bytes(s: &str) -> Option<u64> {
    size(s, None)
}
fn title(re: &Pattern, body: &str) -> Option<String> {
    first(re, body).map(clean)
}
fn resize(web: &mut Web<'_>, page: &mut Page) -> Result<(), Error> {
    if !page.body.contains("rel=\"next\"") {
        return Ok(());
    }
    let Some(menu) = first(
        rx!(r#"<select id="fda-pp"[^>]*>(.*?)</select>"#),
        &page.body,
    ) else {
        return Ok(());
    };
    let max = column(rx!(r#"<option value="(\d+)""#), menu)
        .iter()
        .filter_map(|s| s.parse::<u32>().ok())
        .max();
    if let Some(n) = max
        && n > 0
        && !menu.contains(&format!("value=\"{n}\" selected"))
    {
        web.seed_domain("fileditchalbums.st", "fda_pp", &n.to_string());
        *page = get(web, &page.url)?;
    }
    Ok(())
}

fn password(
    web: &mut Web<'_>,
    page: &mut Page,
    pw: Option<&str>,
    one: bool,
) -> Result<Option<String>, Error> {
    let marker = rx!(r#"name\s*=\s*["']?pass(?:["'\s>])"#);
    if !marker.is_match(&page.body) {
        return Ok(None);
    }
    let pw = pw.ok_or(Error::PasswordRequired)?;
    let mut target = page.url.clone();
    let mut body = url::form_urlencoded::Serializer::new(String::new());
    if one {
        target.set_query(Some("lg=en?json=1"));
    } else {
        let html = scraper::Html::parse_document(&page.body);
        let selector = scraper::Selector::parse("form").map_err(|_| Error::Protocol)?;
        let inputs = scraper::Selector::parse("input[name]").map_err(|_| Error::Protocol)?;
        let node = html
            .select(&selector)
            .find(|f| f.select(&inputs).any(|n| n.attr("name") == Some("pass")))
            .ok_or(Error::Protocol)?;
        if let Some(action) = node.attr("action") {
            target = page.url.join(action).map_err(|_| Error::Protocol)?;
            if target.origin() != page.url.origin() {
                return Err(Error::Restricted);
            }
        }
        for input in node.select(&inputs) {
            if let Some(name) = input.attr("name")
                && name != "pass"
            {
                body.append_pair(name, input.attr("value").unwrap_or_default());
            }
        }
    }
    body.append_pair("pass", pw);
    *page = web.page(Method::Post(body.finish()), &target)?;
    if marker.is_match(&page.body) || matches!(page.status, 401 | 403) {
        return Err(Error::PasswordRequired);
    }
    if page.status != 200 {
        return Err(Error::Protocol);
    }
    Ok(Some(pw.to_owned()))
}

impl Folder<'_> {
    pub(super) fn html(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        let mut url = self.url.clone();
        match self.site {
            "1fichier.com" => return self.fichier(web),
            "mega.dp.ua" if url.host_str().is_some_and(|h| h.starts_with("video.")) => {
                let id = url
                    .query()
                    .and_then(|s| s.split_once('='))
                    .ok_or(Error::InvalidUrl)?
                    .1;
                self.add(Entry::new(endpoint(&format!(
                    "https://www.youtube.com/watch?v={id}"
                ))?));
                return Ok(());
            }
            "grosfichiers.com"
                if !self
                    .id()
                    .split('_')
                    .next()
                    .is_some_and(|s| s.bytes().any(|b| b.is_ascii_uppercase())) =>
            {
                return Err(Error::NotFound);
            }
            "fileditchalbums.st" => {
                url = endpoint(&format!("https://fileditchalbums.st/{}", self.id()))?;
            }
            _ => {}
        }
        for i in 1..=self.options.max_pages {
            let before = self.items.len();
            let mut page = get(web, &url)?;
            if self.site == "send.now" && page.body.contains("Files not found") {
                return Err(Error::NotFound);
            }
            if self.site == "fileditchalbums.st" && i == 1 {
                resize(web, &mut page)?;
            }
            match self.site {
                "send.now" => self.send(&page),
                "krakenfiles.com" => self.kraken(&page)?,
                "fileditchalbums.st" => self.album(&page),
                "buzzheavier.com" | "fuckingfast.net" => self.buzz(&page),
                "sendspace.com" => self.space(&page)?,
                "mega.dp.ua" => {
                    let pw = password(web, &mut page, self.options.password.as_deref(), false)?;
                    self.mega(&page, pw.as_deref())?;
                }
                "grosfichiers.com" => self.gros(&page)?,
                "mountfile.net" => self.mount(&page)?,
                "alfafile.net" | "dood.re" => self.hoster(&page)?,
                _ => return Err(Error::Unsupported),
            }
            if self.full() || before == self.items.len() {
                break;
            }
            let Some(next) = self.next(&page, i + 1) else {
                break;
            };
            url = next;
        }
        Ok(())
    }

    fn next(&self, page: &Page, n: usize) -> Option<Url> {
        let query_page = n.to_string();
        let pattern = match self.site {
            "send.now" => rx!(
                r#"<a class\s*=\s*["']page-link["'][^>]*href\s*=\s*["'](/\?[^"']*op=user_public[^"']*)"#
            ),
            "krakenfiles.com" => rx!(r#"<a[^>]*rel="next"[^>]*href="(/profiles/[^"]+)"#),
            "fileditchalbums.st" => rx!(r#"href="([^"]*[?&]p=\d+)""#),
            _ => return None,
        };
        for raw in column(pattern, &page.body) {
            let u = parse_http_url(raw, Some(&page.url))?;
            if self.site == "fileditchalbums.st" {
                if u.query_pairs().any(|(k, v)| k == "p" && v == query_page) {
                    return page.url.join(&format!("?p={n}")).ok();
                }
            } else if u.origin() == page.url.origin()
                && u.query_pairs().any(|(k, v)| k == "page" && v == query_page)
                && (self.site != "krakenfiles.com"
                    || u.path().split('/').nth(2) == self.url.path().split('/').nth(2))
            {
                return Some(u);
            }
        }
        None
    }

    fn fichier(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        web.seed_domain("1fichier.com", "LG", "en");
        let base = format!("https://1fichier.com/dir/{}", self.id());
        let json = get(web, &endpoint(&format!("{base}?json=1"))?)?;
        let mut page = get(web, &endpoint(&format!("{base}?lg=en"))?)?;
        self.package = title(
            rx!(r">(?:Shared folder|Dossier partagé)\s*(.*?)</"),
            &page.body,
        );
        if json.body.trim_start().starts_with('[') {
            let data = json_body(&json.body)?;
            for f in data.as_array().ok_or(Error::Protocol)? {
                self.add(
                    Entry::new(endpoint(required(f, "link")?)?)
                        .with_name(Some(required(f, "filename")?.to_owned()))
                        .with_size(number(&f["size"])),
                );
            }
        } else {
            let pw = password(web, &mut page, self.options.password.as_deref(), true)?;
            for c in rx!(r#"<a href=["']([^"']+)["'][^>]*>([^<]+)</a>\s*</td>\s*<td[^>]*>([^<]+)"#)
                .captures_iter(&page.body)
            {
                if let Some(u) = parse_http_url(&c[1], Some(&page.url))
                    && u.host_str().and_then(family) == Some(self.site)
                    && u.path() == "/"
                    && u.query()
                        .is_some_and(|q| rx!(r"^[a-z0-9]{5,20}$").is_match(q))
                {
                    self.add(
                        Entry::new(u)
                            .with_name(Some(clean(&c[2])))
                            .with_size(bytes(&c[3]))
                            .with_password(pw.clone()),
                    );
                }
            }
            if self.items.is_empty() {
                return Err(Error::Protocol);
            }
        }
        Ok(())
    }

    fn send(&mut self, p: &Page) {
        self.package = self.url.path().get(3..).map(clean);
        let urls = column(rx!(r#"(/[a-z0-9]{12})(?:["'\s<]|$)"#), &p.body);
        let names = column(rx!(r#"class="tx-dark"[^>]*>([^<]+)</a>"#), &p.body);
        let sizes = column(
            rx!(r#"class="label label-success\s*"[^>]*>([^<]+)</span>"#),
            &p.body,
        );
        for (i, path) in urls.iter().enumerate() {
            if let Some(u) = parse_http_url(path, Some(&p.url)) {
                self.add(
                    Entry::new(u)
                        .with_name((names.len() == urls.len()).then(|| clean(names[i])))
                        .with_size(
                            (sizes.len() == urls.len())
                                .then(|| bytes(sizes[i]))
                                .flatten(),
                        ),
                );
            }
        }
    }

    fn kraken(&mut self, p: &Page) -> Result<(), Error> {
        if p.body.contains("This profile is private") {
            return Err(Error::AccountRequired);
        }
        let user = self
            .url
            .path()
            .split('/')
            .nth(2)
            .ok_or(Error::InvalidUrl)?
            .to_owned();
        let mut path = column(
            rx!(r#"class="breadcrumb-item[^"]*"><a href="/profiles[^"]+"[^>]*>([^<]+)"#),
            &p.body,
        )
        .into_iter()
        .map(clean)
        .collect::<Vec<_>>();
        if let Some(root) = path.first_mut() {
            *root = root.replace("Home", &user);
        }
        let dir = (!path.is_empty()).then(|| path.join("/"));
        if self.package.is_none() {
            self.package = dir.clone().or_else(|| Some(user.clone()));
        }
        let sizes = column(
            rx!(r#"class="nk-file-meta">\s*<div class="tb-sub">([^<]+)"#),
            &p.body,
        );
        let mut index = 0;
        for c in rx!(r#"/view/([a-z0-9]+)/file\.html(?:["'][^>]*>\s*(?:<div class="sl-content">\s*<span[^>]*>)?([^<]+)<)?"#).captures_iter(&p.body){
 let u=endpoint(&format!("https://krakenfiles.com/view/{}/file.html",&c[1]))?;
 if self.seen.contains(&u){continue}
 self.add(Entry::new(u).with_name(Some(clean(c.get(2).map_or(&c[1],|m|m.as_str())))).with_subdir(dir.clone()).with_size(sizes.get(index).and_then(|s|bytes(s))));
 index+=1;
 }
        for id in column(rx!(r#"data-id="([a-z0-9_-]+)" data-dirname="#), &p.body) {
            self.add(Entry::new(endpoint(&format!(
                "https://krakenfiles.com/profiles/{user}/files/{id}"
            ))?));
        }
        Ok(())
    }

    fn album(&mut self, p: &Page) {
        if self.package.is_none() {
            self.package = title(rx!(r#"<h1 class="title"[^>]*>\s*([^<]+)"#), &p.body)
                .or_else(|| Some(self.id().to_owned()));
        }
        for card in column(
            rx!(r#"<article class="card"[^>]*>(.*?)</article>"#),
            &p.body,
        ) {
            if let Some(c) =
                rx!(r#"<a class="name"[^>]*href="([^"]+)"[^>]*>([^<]*)</a>"#).captures(card)
                && let Some(url) = parse_http_url(&c[1], Some(&p.url))
            {
                self.add(
                    Entry::new(url).with_name(Some(clean(&c[2]))).with_size(
                        first(rx!(r#"<span class="size">([^<]+)"#), card).and_then(bytes),
                    ),
                );
            }
        }
    }

    fn buzz(&mut self, p: &Page) {
        self.package = title(rx!(r#"name="title" content="([^"]+)"#), &p.body);
        for row in p.body.split("</tr>") {
            for c in rx!(r#"href="(/[a-z0-9]{12})"[^>]*>([^<]*)"#).captures_iter(row) {
                if &c[1] != p.url.path()
                    && let Some(url) = parse_http_url(&c[1], Some(&p.url))
                {
                    self.add(Entry::new(url).with_name(Some(clean(&c[2]))).with_size(
                        first(rx!(r#"<td class="text-center"[^>]*>([^<]+)"#), row).and_then(bytes),
                    ));
                }
            }
        }
        if self.items.is_empty() {
            for path in column(rx!(r#"(/[a-z0-9]{12})""#), &p.body) {
                if path != p.url.path()
                    && let Some(url) = parse_http_url(path, Some(&p.url))
                {
                    self.add(Entry::new(url));
                }
            }
        }
        if self.items.is_empty() {
            self.add(Entry::new(selected(&p.url, self.id())).with_name(self.package.clone()));
        }
    }
    fn space(&mut self, p: &Page) -> Result<(), Error> {
        let b = &p.body;
        if b.contains("404 Page Not Found") || b.contains("It has either been moved") {
            return Err(Error::NotFound);
        }
        if b.contains("This folder is currently empty") {
            return Err(Error::Empty);
        }
        if self.url.path().starts_with("/filegroup/") {
            let mut crc = flate2::Crc::new();
            crc.update(&percent_encoding::percent_decode_str(self.id()).collect::<Vec<_>>());
            self.package = Some(format!("Multiple Downloads {:08x}", crc.sum()));
            for row in column(rx!(r#"<div class="groupedFile">(.*?)</div>\s*</div>"#), b) {
                let c = rx!(r"<h4><b>(.*?)</b>\s*(.*?)</h4>")
                    .captures(row)
                    .ok_or(Error::Protocol)?;
                let u = crate::crawl::extract_href_urls(row, &p.url)
                    .into_iter()
                    .next()
                    .ok_or(Error::Protocol)?;
                self.add(
                    Entry::new(u)
                        .with_name(Some(clean(&c[1])))
                        .with_size(bytes(&c[2])),
                );
            }
            return Ok(());
        }
        self.package = column(rx!(r#"<h1 class="droid"[^>]*>([^<]+)"#), b)
            .last()
            .map(|s| clean(s))
            .or_else(|| {
                title(
                    rx!(r#"rel="alternate" TYPE="application/rss\+xml" title="([^"]+)"#),
                    b,
                )
            });
        let sizes = column(rx!(r"</td>\s*<td>\s*(\d+[^<]+)</td>"), b);
        let mut i = 0;
        for c in rx!(r#"href=["']([^"']+)["'][^>]*>([^<]*)"#).captures_iter(b) {
            let Some(url) = parse_http_url(&c[1], Some(&p.url)) else {
                continue;
            };
            if url.path() == p.url.path()
                || self.seen.contains(&url)
                || !url
                    .host_str()
                    .is_some_and(|h| on_domain(h, "sendspace.com"))
            {
                continue;
            }
            let entry = if rx!(r"^/(file|pro/dl)/[a-z0-9]+$").is_match(url.path()) {
                let len = sizes.get(i).and_then(|s| bytes(s));
                i += 1;
                Entry::new(url).with_name(Some(clean(&c[2]))).with_size(len)
            } else if is_container(&url) {
                Entry::new(url)
            } else {
                continue;
            };
            self.add(entry.with_subdir(self.package.clone()));
        }
        Ok(())
    }

    fn mega(&mut self, p: &Page, pw: Option<&str>) -> Result<(), Error> {
        if p.body.contains("Файл не найден") {
            return Err(Error::NotFound);
        }
        for row in column(
            rx!(r#"<tr><td><div class="urlfile"(.*?)</td></tr>"#),
            &p.body,
        ) {
            if let Some(url) = crate::crawl::extract_plaintext_urls(row, None)
                .into_iter()
                .find(|u| {
                    u.host_str().and_then(family) == Some(self.site)
                        && rx!(r"^/(?:[a-z]{2}/)?f/\d+/[a-f0-9]{32}$").is_match(u.path())
                })
            {
                self.add(
                    Entry::new(url)
                        .with_name(title(rx!(r">([^<>]+)</div>"), row))
                        .with_size(first(rx!(r"<td style=[^>]*>([^<]+)"), row).and_then(bytes))
                        .with_password(pw.map(str::to_owned)),
                );
            }
        }
        Ok(())
    }

    fn gros(&mut self, p: &Page) -> Result<(), Error> {
        if p.downloadable {
            self.add(Entry::new(p.url.clone()));
            return Ok(());
        }
        if p.body.contains("Sorry, the files are no longer available") {
            return Err(Error::NotFound);
        }
        self.package = self.id().split('_').next().map(str::to_owned);
        let mut seen = HashSet::new();
        let mut paths = column(rx!(r#"(/[a-z0-9]+_[a-z0-9]+)""#), &p.body);
        paths.retain(|s| *s != p.url.path() && seen.insert(*s));
        let sizes = column(rx!(r#"class="file_size">(\d+[^<]+)"#), &p.body);
        let names = column(rx!(r#"class="file_name">\s*<a [^>]*>([^<]+)"#), &p.body);
        if !sizes.is_empty() && paths.len() == sizes.len() + 1 {
            paths.remove(0);
        }
        for (i, path) in paths.iter().enumerate() {
            let url = parse_http_url(path, Some(&p.url)).ok_or(Error::Protocol)?;
            self.add(
                Entry::new(url)
                    .with_name((names.len() == paths.len()).then(|| clean(names[i])))
                    .with_size(
                        (sizes.len() == paths.len())
                            .then(|| bytes(sizes[i]))
                            .flatten(),
                    ),
            );
        }
        Ok(())
    }

    fn mount(&mut self, p: &Page) -> Result<(), Error> {
        if !is_container(&p.url) || rx!(r"Folder (?:was deleted|is empty)").is_match(&p.body) {
            return Err(Error::NotFound);
        }
        self.package = title(
            rx!(r#"Download files from folder ([^<>"]*?)(?:</h2>| &mdash; Upload)"#),
            &p.body,
        );
        for c in rx!(r#""(/[a-z0-9]+)" target="_blank">([^<]*)</a></td>\s*<td>([^<]*)"#)
            .captures_iter(&p.body)
        {
            let url = parse_http_url(&c[1], Some(&p.url)).ok_or(Error::Protocol)?;
            self.add(
                Entry::new(url)
                    .with_name(Some(clean(&c[2])))
                    .with_size(bytes(&c[3])),
            );
        }
        if self.items.is_empty() && !p.body.contains("class=\"tlist\"") {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    fn hoster(&mut self, p: &Page) -> Result<(), Error> {
        let dood = self.site == "dood.re";
        if dood
            && rx!(r#"not_found"|<title>Video not found|>video you are looking for is not found"#)
                .is_match(&p.body)
        {
            return Err(Error::NotFound);
        }
        self.package = if dood {
            title(rx!(r"<title>([^<]+) - DoodStream</title>"), &p.body)
                .or_else(|| {
                    title(
                        rx!(r#"<h1 class="font-weight-bold text-center"[^>]*>([^<]+)"#),
                        &p.body,
                    )
                })
                .or_else(|| Some(self.id().to_owned()))
        } else {
            title(
                rx!(r#"class="ico_folder"[^>]*>\s*</span>([^<]+)<em"#),
                &p.body,
            )
        };
        let rows = column(
            rx!(
                r#"<li class="d-flex flex-wrap align-items-center justify-content-between mb-2">(.*?)</li>"#
            ),
            &p.body,
        );
        let pattern = if dood {
            rx!(r"^/[ed]/[a-z0-9]+$")
        } else {
            rx!(r"^/file/[a-z0-9]+$")
        };
        let mut seen = HashSet::new();
        let urls = crate::crawl::extract_href_urls(&p.body, &p.url)
            .into_iter()
            .chain(crate::crawl::extract_plaintext_urls(&p.body, None))
            .filter(|u| {
                u.host_str().and_then(family) == Some(self.site)
                    && pattern.is_match(u.path())
                    && seen.insert(u.clone())
            })
            .collect::<Vec<_>>();
        for (i, url) in urls.iter().enumerate() {
            let mut entry = Entry::new(url.clone());
            if dood {
                let row = if rows.len() == urls.len() {
                    rows[i]
                } else {
                    ""
                };
                let name =
                    title(rx!(r#"class="name"[^>]*>\s*<h4>([^<]+)"#), row).unwrap_or_else(|| {
                        url.path().rsplit('/').next().unwrap_or_default().to_owned()
                    });
                let filename = if name.to_ascii_lowercase().ends_with(".mp4") {
                    name
                } else {
                    format!("{name}.mp4")
                };
                entry = entry.with_name(Some(filename)).with_size(
                    first(rx!(r#"class="d-inline-block mr-1">\s*(\d+[^<]+)"#), row).and_then(bytes),
                );
            }
            self.add(entry);
        }
        Ok(())
    }
}
