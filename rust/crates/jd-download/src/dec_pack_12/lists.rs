use super::{
    Crawler, Entry, Error, HashSet, Result, Url, decode, first, join, leaf, required, rx, size,
    url_name, values,
};
impl Crawler<'_> {
    pub(super) fn ghost(&mut self, u: &Url) -> Result<()> {
        let b = self.get(u)?.body;
        if let Some(link) = first(
            rx!(
                r#"href=["'](https?://drive\.google\.com/[^"']+)["']>\s*<i class=["']fab fa-google-drive"#
            ),
            &b,
        ) {
            return self.add(link);
        }
        if !b.contains(&format!("abuses?file={}", &u[url::Position::BeforePath..])) {
            return Err(Error::NotFound);
        }
        let name = first(rx!("<title>([^<]+) — RGhost — file sharing</title>"), &b).map(decode);
        let bytes = first(rx!(r#"class=["']nowrap["']>\(([^)]+)\)"#), &b)
            .or_else(|| first(rx!(r"([\d.]+ ?(?:KB|MB|GB))"), &b))
            .and_then(|s| size(s, None));
        self.push(Entry::new(u.clone()).with_name(name).with_size(bytes));
        Ok(())
    }
    pub(super) fn directory(&mut self, u: &Url) -> Result<()> {
        let mut stack = vec![(u.clone(), String::new())];
        let mut visited = HashSet::new();
        while let Some((next, dir)) = stack.pop() {
            if self.full() || visited.len() >= self.options.max_pages {
                break;
            }
            if !visited.insert(next.clone()) {
                continue;
            }
            let p = self.get(&next)?;
            if p.body.contains("Access denied") {
                return Err(Error::Restricted);
            }
            let mut children = Vec::new();
            for row in rx!(
                r#"href=["']([^"']+)["'](?:\s*title=.*?)?>[^<]*</a>\s*</td>\s*<td>([^<]*)</td>"#
            )
            .captures_iter(&p.body)
            {
                if row[1].starts_with("..") {
                    continue;
                }
                let target = join(&p.url, &row[1])?;
                if target.origin() != u.origin() {
                    continue;
                }
                let name = url_name(leaf(&target));
                let raw = row[2].trim();
                if raw == "-" {
                    if let Some(part) = name {
                        children.push((target, format!("{dir}/{part}")));
                    }
                } else {
                    let bytes = size(&format!("{raw}b"), None);
                    self.push(
                        Entry::new(target)
                            .with_name(name)
                            .with_size(bytes)
                            .with_package(dir.rsplit('/').next().map(str::to_owned))
                            .with_subdir(Some(dir.clone())),
                    );
                }
            }
            stack.extend(children.into_iter().rev());
        }
        Ok(())
    }
    pub(super) fn rapid(&mut self, u: &Url) -> Result<()> {
        let id = required(rx!(r"/folder/(\d+)/"), u.path())?;
        let mut next = u.clone();
        let mut last = 1;
        for n in 1..=self.options.max_pages {
            let p = self.get(&next)?;
            let b = &p.body;
            if b.contains("E_FOLDERNOTFOUND") {
                return Err(Error::NotFound);
            }
            if rx!(r#"class=["']empty["']"#).is_match(b) {
                return Err(Error::Empty);
            }
            if n == 1 {
                self.title = Some(decode(
                    first(rx!(r"Downloading\s*:\s*</strong>(.*?)</p>"), b)
                        .or_else(|| first(rx!("<title>Download file (.*?)</title>"), b))
                        .unwrap_or(id)
                        .trim(),
                ));
                last = rx!(r#"/folder/(\d+)/[^>"']*?page=(\d+)"#)
                    .captures_iter(b)
                    .filter(|c| &c[1] == id)
                    .filter_map(|c| c[2].parse::<usize>().ok())
                    .max()
                    .unwrap_or(1);
            }
            let before = self.items.len();
            for c in
                rx!(r#"["'](/file/(?:[a-z0-9]{32}|\d+)/([^"']+))["'].*?>\s*([\d.]+ (?:KB|MB|GB))"#)
                    .captures_iter(b)
            {
                self.push(
                    Entry::new(join(&p.url, &c[1])?)
                        .with_name(Some(c[2].trim_end_matches(".html").to_owned()))
                        .with_size(size(&c[3], None)),
                );
            }
            for raw in values(
                rx!(r#"<td>\s*<a href=["'](/folder/\d+/[^<>"'/]+\.html)["']"#),
                b,
            ) {
                self.push(Entry::new(join(&p.url, raw)?));
            }
            if before == self.items.len() || self.full() || n >= last || n == self.options.max_pages
            {
                break;
            }
            next = p.url;
            next.set_query(Some(&format!("page={}", n + 1)));
            self.wait(2)?;
        }
        Ok(())
    }
    pub(super) fn profile(&mut self, u: &Url) -> Result<()> {
        let user = required(rx!(r"/performer/([^/]+)"), u.path())?;
        self.title = Some(decode(user));
        let mut next = u.clone();
        for n in 1..=self.options.max_pages {
            let before = self.items.len();
            let p = self.get(&next)?;
            let b = &p.body;
            let path = if self.site == "recordbate.com" {
                for slug in values(rx!(r#"/videos/([^<>"'/\s]+)"#), b) {
                    self.push(
                        Entry::new(join(&p.url, &format!("/videos/{slug}"))?)
                            .with_name(Some(format!("{slug}.mp4"))),
                    );
                }
                let page_link = rx!(
                    r#"(/performer/[^/"']+/\d+)["'] class=["']page-link["'] data-ci-pagination-page=["'](\d+)"#
                );
                page_link
                    .captures_iter(b)
                    .find(|c| c[2].parse::<usize>() == Ok(n + 1))
                    .map(|c| c[1].to_owned())
            } else {
                for c in rx!(r"(/video/(\d+)/play)").captures_iter(b) {
                    let detail = b[c.get(0).ok_or(Error::Protocol)?.end()..]
                        .split("/video/")
                        .next()
                        .unwrap_or_default()
                        .split("</div>")
                        .next()
                        .unwrap_or_default();
                    let name = detail.contains("video-info-sub").then(|| {
                        let prefix = first(rx!(r"(\d{4}-\d{2}-\d{2}) \d{2}:\d{2}"), detail)
                            .map(|v| format!("{v}_"))
                            .unwrap_or_default();
                        format!("{prefix}{user}_{}.mp4", &c[2])
                    });
                    self.push(Entry::new(join(&p.url, &c[1])?).with_name(name));
                }
                let path = format!("/performer/{user}/page/{}", n + 1);
                b.contains(&path).then_some(path)
            };
            if self.full() || before == self.items.len() {
                break;
            }
            let Some(path) = path else { break };
            next = join(&p.url, &path)?;
        }
        Ok(())
    }
}
