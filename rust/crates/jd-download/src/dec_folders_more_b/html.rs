use super::{
    Entry, Error, Folder, HashSet, Method, Page, Web, checked, endpoint, extract_href_urls, family,
    first, get,
    listings::{clean, link},
    rx, site_host, size, url_name,
};
use scraper::{Html, Selector};

fn submit(web: &mut Web<'_>, p: &Page, pass: Option<&str>) -> Result<Page, Error> {
    let doc = Html::parse_document(&p.body);
    let forms = Selector::parse("form").map_err(|_| Error::Protocol)?;
    let inputs = Selector::parse("input[name]").map_err(|_| Error::Protocol)?;
    let form = doc
        .select(&forms)
        .find(|f| {
            if pass.is_some() {
                f.attr("name") == Some("passwordprotected_archive")
            } else {
                f.select(&inputs).any(|i| {
                    i.attr("name") == Some("q") && i.attr("value") == Some("age_confirmation")
                })
            }
        })
        .ok_or(Error::Protocol)?;
    let target = match form.attr("action").filter(|s| !s.is_empty()) {
        Some(raw) => link(&p.url, raw)?,
        None => p.url.clone(),
    };
    if target.origin() != p.url.origin() {
        return Err(Error::Restricted);
    }
    let mut body = url::form_urlencoded::Serializer::new(String::new());
    let key = "passwordprotected_archive[password]";
    for input in form.select(&inputs) {
        if let Some(name) = input.attr("name")
            && name != key
            && input.attr("disabled").is_none()
        {
            body.append_pair(name, input.attr("value").unwrap_or_default());
        }
    }
    if let Some(pw) = pass {
        body.append_pair(key, pw);
    }
    let response = web.page(Method::Post(body.finish()), &target)?;
    if pass.is_some() && matches!(response.status, 401 | 403) {
        return Err(Error::PasswordRequired);
    }
    checked(response)
}
impl Folder<'_> {
    pub(super) fn html(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        if matches!(self.site, "myrient.erista.me" | "solidfiles.com") {
            return self.directory(web);
        }
        if self.site == "thisvid.com" && self.url.path().starts_with("/playlist/") {
            let path = rx!(r"^/playlist/\d+/videos?/").replace_all(self.url.path(), "/videos/");
            self.add(Entry::new(link(&self.url, &path)?));
            return Ok(());
        }
        if self.site == "uploader.jp" && rx!(r"^/[^/]+/download/\d+").is_match(self.url.path())
            || self.site == "pornhost.com" && rx!(r"\.html$").is_match(self.url.path())
        {
            self.add(Entry::new(self.url.clone()));
            return Ok(());
        }
        let mut p = get(web, &self.url)?;
        match self.site {
            "workupload.com" => {
                let form = rx!(r#"<form\b[^>]*name=["']passwordprotected_archive["']"#);
                let protected = form.is_match(&p.body);
                if protected {
                    let pw = self.password()?;
                    p = submit(web, &p, Some(pw))?;
                    if form.is_match(&p.body) {
                        return Err(Error::PasswordRequired);
                    }
                }
                self.work(&p, protected)
            }
            "uploader.jp" => {
                if p.body.contains("age_confirmation") {
                    p = submit(web, &p, None)?;
                }
                if rx!(r"404 File Not found<|Page not found").is_match(&p.body) {
                    return Err(Error::NotFound);
                }
                for c in rx!(r#"["'](https?://[^/"]+/[^/"]+/download/\d+)["']"#)
                    .captures_iter(&p.body)
                    .take(self.options.max_items)
                {
                    self.add(Entry::new(endpoint(&c[1])?));
                }
                if self.items.is_empty() {
                    return Err(Error::NotFound);
                }
                Ok(())
            }
            "qiwi.gg" => self.qiwi(&p),
            "simfileshare.net" => self.sim(&p),
            "ufile.io" => self.ufile(&p),
            "saikoanimes.net" => self.saiko(&p),
            "wrzuta.net" => self.wrzuta(&p),
            "pornhost.com" => self.pornhost(&p),
            "thisvid.com" => self.thisvid(&p),
            "upstore.net" => {
                if site_host(&p.url) != Some(self.site)
                    || rx!(r">\s*Folder (?:is empty|was deleted)\s*<").is_match(&p.body)
                {
                    return Err(Error::NotFound);
                }
                for c in rx!(r#"<td class=["']left["']>\s*<a href=["'](/[a-z0-9]+)["']"#)
                    .captures_iter(&p.body)
                    .take(self.options.max_items)
                {
                    self.add(Entry::new(endpoint(&format!(
                        "https://upstore.net{}",
                        &c[1]
                    ))?));
                }
                Ok(())
            }
            "xup.in" => {
                for c in rx!(r#"href=["'](https?://www\.xup\.in/dl,\d+/[^"']*/)["']"#)
                    .captures_iter(&p.body)
                    .take(self.options.max_items)
                {
                    self.add(Entry::new(endpoint(&c[1])?));
                }
                Ok(())
            }
            _ => {
                self.hoster_links(&p);
                Ok(())
            }
        }
    }
    fn hoster_links(&mut self, p: &Page) {
        let upfiles = self.site == "upfiles.com";
        let links: Vec<_> = extract_href_urls(&p.body, &p.url)
            .into_iter()
            .filter(|u| {
                u.host_str().and_then(family) == Some(self.site)
                    && if upfiles {
                        rx!(r"^/[a-z0-9]{2,}$").is_match(u.path())
                            && u.path().bytes().any(|b| b.is_ascii_uppercase())
                    } else {
                        rx!(r"^/[a-z0-9]+/file$").is_match(u.path())
                    }
            })
            .collect();
        if upfiles {
            self.package = Some(clean(
                first(rx!(r"<h3>Folder\s*:\s*([^<]+)"), &p.body).unwrap_or_else(|| self.id()),
            ));
        } else {
            self.package = first(rx!(r#"/folder["'][^>]*>([^<]+)</a>"#), &p.body).map(clean);
        }
        let names: Vec<_> = rx!(r#"class=["']d-file-name["'][^>]*>([^<]+)</a>"#)
            .captures_iter(&p.body)
            .map(|c| clean(&c[1]))
            .collect();
        let matching = !upfiles && names.len() == links.len();
        let average = first(rx!(r#"class=["']col["']>\s*<span>\((\d+[^)]+)\)"#), &p.body)
            .and_then(|s| size(s, None)?.checked_div(links.len() as u64));
        for (i, url) in links.into_iter().take(self.options.max_items).enumerate() {
            let mut e = Entry::new(url);
            if matching {
                e = e.with_name(names.get(i).cloned()).with_size(average);
            }
            self.add(e);
        }
    }
    fn saiko(&mut self, p: &Page) -> Result<(), Error> {
        self.package = self
            .url
            .query()
            .and_then(|q| q.split_once('='))
            .map(|(_, id)| id.to_owned());
        for row in rx!(r#"<nav class=["']container-down["'].*?</nav>"#).find_iter(&p.body) {
            let html = row.as_str();
            let raw = first(rx!(r#"data-url=["'](http[^"']+)"#), html).ok_or(Error::Protocol)?;
            let mut e = Entry::new(endpoint(raw)?);
            let mut path = self.package.clone();
            if raw.contains("folderr") {
                if let Some(name) = first(rx!(r#"down-folder["'][^>]*></i>([^<]+)"#), html) {
                    path = Some(format!(
                        "{}/{}",
                        self.package.as_deref().unwrap_or_default(),
                        clean(name)
                    ));
                }
            } else {
                e = e
                    .with_name(first(rx!(r#"down-icon["']></i>([^<]+)"#), html).map(clean))
                    .with_size(
                        first(rx!(r#"class=["']tumbup["'][^>]*>([^<]+)"#), html)
                            .and_then(|s| size(s, None)),
                    );
            }
            self.add(e.with_subdir(path));
            if self.full() {
                break;
            }
        }
        if self.items.is_empty() {
            return Err(Error::NotFound);
        }
        Ok(())
    }
    fn wrzuta(&mut self, p: &Page) -> Result<(), Error> {
        if p.body.contains("Nie ma takiego foldera") {
            return Err(Error::NotFound);
        }
        if p.body.contains("Brak plików do wyświetlenia") {
            return Err(Error::Empty);
        }
        self.package = Some(
            clean(
                first(rx!(r#"<h5 class=["']mb-0["']>([^<]+)"#), &p.body)
                    .unwrap_or_else(|| self.id()),
            )
            .replacen("Folder – ", "", 1),
        );
        let mut seen = HashSet::new();
        for row in rx!(r"<tr>\s*<td>.*?</tr>").find_iter(&p.body) {
            let Some(c) = rx!(r#"(/file/([a-z0-9]{20})(?:/([^/"'<>]+))?)"#).captures(row.as_str())
            else {
                continue;
            };
            if !seen.insert(c[2].to_owned()) {
                continue;
            }
            let len =
                first(rx!(r"<td>([\d.]+ [^<]+)</td>"), row.as_str()).and_then(|s| size(s, None));
            self.add(
                Entry::new(link(&p.url, &c[1])?)
                    .with_name(c.get(3).and_then(|s| url_name(s.as_str())))
                    .with_size(len),
            );
            if self.full() {
                break;
            }
        }
        Ok(())
    }
    fn pornhost(&mut self, p: &Page) -> Result<(), Error> {
        let movie = rx!(
            r"moviecontainer|flashmovie|play this movie|createPlayer|The movie needs to be converted first|jwplayer"
        );
        if p.url.path().starts_with("/embed/") || movie.is_match(&p.body) {
            self.add(Entry::new(self.url.clone()));
            return Ok(());
        }
        if rx!(r"gallery not found|You will be redirected to").is_match(&p.body)
            || !p.body.contains("report button")
        {
            return Err(Error::NotFound);
        }
        self.package = first(
            rx!(r"<title>pornhost\.com - free file hosting with a twist - gallery(.*?)</title>"),
            &p.body,
        )
        .or_else(|| {
            first(
                rx!(r#"id="url" value="http://(?:www\.)?pornhost\.com/(.*?)/""#),
                &p.body,
            )
        })
        .map(|s| format!("Gallery {}", clean(s)));
        for re in [
            rx!(r#"class=["']thumb["']>\s*<a href=["']([^"']+)"#),
            rx!(r#""(https?://(?:www\.)?pornhost\.com/\d+/\d+\.html)""#),
        ] {
            for c in re.captures_iter(&p.body).take(self.options.max_items) {
                self.add(Entry::new(link(&p.url, &c[1])?));
            }
            if !self.items.is_empty() {
                return Ok(());
            }
        }
        self.add(Entry::new(self.url.clone()));
        Ok(())
    }
    fn thisvid(&mut self, p: &Page) -> Result<(), Error> {
        let title = self.id().replace('-', " ");
        self.package = Some(title.clone());
        let resolution =
            rx!(r"^https?://media\.thisvid\.com/contents/albums/main/(\d+x\d+)/\d+/\d+/\d+\.jpg$");
        let high = first(
            rx!(r#"class=["']photo-holder["']>\s*<img src=["']([^"']+)"#),
            &p.body,
        )
        .and_then(|s| first(resolution, s))
        .unwrap_or("700x525");
        for c in rx!(r#"class=["']tumbpu["']>\s*<img src=["'](https?://[^"']+)"#)
            .captures_iter(&p.body)
            .take(self.options.max_items)
        {
            let raw = &c[1];
            let url = first(resolution, raw)
                .map_or_else(|| raw.to_owned(), |low| raw.replacen(low, high, 1));
            self.add(
                Entry::new(endpoint(&url)?)
                    .with_name(Some(format!("{title}_{}.jpg", self.items.len() + 1))),
            );
        }
        Ok(())
    }
}
