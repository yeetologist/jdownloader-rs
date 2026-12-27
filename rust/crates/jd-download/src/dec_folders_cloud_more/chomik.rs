use super::{
    Crawl, Entry, Error, Method, Page, Result, Url, ajax, checked, decode, first, join, json, rx,
    size, unescape,
};
use scraper::{Html, Selector};

fn selector(s: &str) -> Result<Selector> {
    Selector::parse(s).map_err(|_| Error::Protocol)
}
fn input(html: &Html, name: &str) -> Option<String> {
    html.select(&Selector::parse("input").ok()?)
        .find(|i| {
            i.attr("name").is_some_and(|v| v.eq_ignore_ascii_case(name))
                || i.attr("id") == Some(name)
        })?
        .attr("value")
        .map(str::to_owned)
}
impl Crawl<'_> {
    pub(super) fn chomik(&mut self, u: &Url) -> Result<()> {
        if rx!(r"^//?video\.ashx").is_match(u.path()) {
            self.add(Entry::new(u.clone()));
            return Ok(());
        }
        let mut p = self.get(u)?;
        for _ in 0..2 {
            if !rx!("LoginToFolder|LoginToProtectedWindow").is_match(&p.body) {
                break;
            }
            self.chomik_password(&p)?;
            p = self.get(u)?;
        }
        if rx!("LoginToFolder|LoginToProtectedWindow").is_match(&p.body) {
            return Err(Error::PasswordRequired);
        }
        if rx!("Nie znaleziono - błąd 404|Chomik o takiej nazwie nie istnieje").is_match(&p.body)
        {
            return Err(Error::NotFound);
        }
        if p.body.contains("Konto czasowo zablokowane") {
            return Err(Error::Restricted);
        }
        if let Some(name) = first(rx!(r"Download:\s*<b>([^<]+)"), &p.body) {
            let bytes =
                first(rx!(r#"class="fileSize">([^<]+)"#), &p.body).and_then(|s| size(s, None));
            let url = first(
                rx!(r#"id="fileDetails"[^>]*>\s*<h1[^>]*><a href="(/[^"]+)""#),
                &p.body,
            )
            .map(|path| join(u, path))
            .transpose()?
            .unwrap_or_else(|| u.clone());
            self.add(
                Entry::new(url)
                    .with_name(Some(decode(name)))
                    .with_size(bytes),
            );
            return Ok(());
        }
        let html = Html::parse_document(&p.body);
        let path = input(&html, "FolderAddress")
            .and_then(|s| Url::parse(&s).ok())
            .unwrap_or_else(|| u.clone());
        self.package = Some(unescape(
            &rx!(r"\*([a-f0-9]{2})").replace_all(path.path().trim_matches('/'), "%$1"),
        ));
        let user = ["chomikId", "ChomikName", "__accno", "__accname", "friendId"]
            .iter()
            .find_map(|s| input(&html, s));
        let folder = input(&html, "FolderId");
        let token = input(&html, "__RequestVerificationToken");
        let start = first(rx!(",([0-9]{1,3})$"), u.path())
            .and_then(|v| v.parse().ok())
            .unwrap_or(1usize);
        let end = rx!(r#"class="" rel="([0-9]+)""#)
            .captures_iter(&p.body)
            .filter_map(|c| c.get(1)?.as_str().parse().ok())
            .max()
            .unwrap_or(start)
            .max(start);
        for n in (start..=end).take(self.options.max_pages) {
            let body = if let (Some(user), Some(folder), Some(token)) = (&user, &folder, &token) {
                let form = url::form_urlencoded::Serializer::new(String::new())
                    .append_pair("ChomikName", user)
                    .append_pair("folderId", folder)
                    .append_pair("__RequestVerificationToken", token)
                    .append_pair("pageNr", &n.to_string())
                    .finish();
                let page = checked(self.web.page_with_headers(
                    Method::Post(form),
                    &join(u, "/action/Files/FilesList")?,
                    &ajax(),
                )?)?;
                page.body
            } else if n == start {
                p.body.clone()
            } else {
                break;
            };
            self.chomik_rows(u, &body)?;
            if self.full() {
                break;
            }
        }
        Ok(())
    }

    fn chomik_password(&mut self, p: &Page) -> Result<()> {
        let pw = self
            .options
            .password
            .as_deref()
            .ok_or(Error::PasswordRequired)?;
        let html = Html::parse_document(&p.body);
        let forms = selector(
            r#"form#LoginToFolder,form[action$="/action/UserAccess/LoginToProtectedWindow"]"#,
        )?;
        let form = html.select(&forms).next().ok_or(Error::Protocol)?;
        let target = join(&p.url, form.attr("action").ok_or(Error::Protocol)?)?;
        if target.origin() != p.url.origin() {
            return Err(Error::Restricted);
        }
        let mut data = url::form_urlencoded::Serializer::new(String::new());
        for field in form.select(&selector("input[name]")?) {
            if let Some(name) = field.attr("name")
                && !matches!(name, "Password" | "Remember")
            {
                data.append_pair(name, field.attr("value").unwrap_or_default());
            }
        }
        data.append_pair("Password", pw)
            .append_pair("Remember", "False");
        let answer = self
            .web
            .page_with_headers(Method::Post(data.finish()), &target, &ajax())?;
        if matches!(answer.status, 401 | 403) || answer.body.contains("LoginToProtectedWindow") {
            return Err(Error::PasswordRequired);
        }
        let body = checked(answer)?.body;
        if form.attr("id") == Some("LoginToFolder") && json(&body)?["IsSuccess"] != true {
            return Err(Error::PasswordRequired);
        }
        Ok(())
    }

    fn chomik_rows(&mut self, u: &Url, body: &str) -> Result<()> {
        let html = Html::parse_fragment(body);
        let links = selector(r#"a[href^="/"]"#)?;
        let bold = selector("span.bold")?;
        let titles = selector(".downloadContext[title],[data-title]")?;
        let ids = selector("[rel]")?;
        let mut files = selector(".fileItemContainer")?;
        if html.select(&files).next().is_none() {
            files = selector(".fileinfo.tab")?;
        }
        for row in html.select(&files) {
            let fid = row
                .attr("rel")
                .or_else(|| row.select(&ids).next()?.attr("rel"))
                .ok_or(Error::Protocol)?;
            let target = if let Some(path) = row.select(&links).next().and_then(|a| a.attr("href"))
            {
                join(u, path)?
            } else {
                join(
                    u,
                    &format!("{}/dummy,{fid}.dummy", u.path().trim_end_matches('/')),
                )?
            };
            let mut name = row
                .select(&titles)
                .next()
                .and_then(|a| a.attr("title").or_else(|| a.attr("data-title")))
                .map(str::to_owned)
                .or_else(|| {
                    row.select(&bold)
                        .next()
                        .map(|a| a.text().collect::<String>())
                })
                .unwrap_or_else(|| fid.to_owned());
            let raw = row.html();
            if let Some(ext) = first(rx!(r#"</span>(\.[^<>"/\s]+)\s*</a>"#), &raw)
                && !name.ends_with(ext)
            {
                name.push_str(ext);
            }
            let bytes = first(rx!(r">\s*([0-9]+(?:,[0-9]+)? [a-z]{1,5})\s*<"), &raw)
                .and_then(|s| size(&s.replace(',', "."), None));
            self.add(
                Entry::new(target)
                    .with_name(Some(name))
                    .with_size(bytes)
                    .with_subdir(self.package.clone()),
            );
            if self.full() {
                return Ok(());
            }
        }
        for folder in html.select(&selector("#foldersList a[rel][title]")?) {
            if let Some(href) = folder.attr("href")
                && href.starts_with(u.path())
                && href != u.path()
            {
                self.add(
                    Entry::new(join(u, href)?)
                        .with_subdir(self.package.clone())
                        .with_password(self.options.password.clone()),
                );
                if self.full() {
                    break;
                }
            }
        }
        Ok(())
    }
}
