use super::{
    Entry, Error, Folder, HashSet, HeaderMap, ResultOf, Url, Value, Web, decode, field, file,
    first, get, join, json, leaf, list, number, required, routes, rx, size, url, url_name,
};
fn csv(line: &str) -> Vec<String> {
    let mut fields = vec![];
    let mut value = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                value.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => fields.push(std::mem::take(&mut value)),
            _ => value.push(c),
        }
    }
    fields.push(value);
    fields
}
fn next_data(body: &str) -> Option<Value> {
    for c in rx!(r"<script>self\.__next_f\.push\((.*?)\)</script>").captures_iter(body) {
        let Ok(push) = json(&c[1]) else { continue };
        let Some((_, payload)) = push[1].as_str().and_then(|s| s.split_once(':')) else {
            continue;
        };
        if let Ok(mut data) = json(payload.trim())
            && data[3]["folder"].is_object()
        {
            return Some(data[3].take());
        }
    }
    None
}
fn factory_url(key: &str, name: Option<&str>) -> ResultOf<Url> {
    let mut u = url(&format!("https://www.filefactory.com/file/{key}"))?;
    if let Some(name) = name {
        u.path_segments_mut()
            .map_err(|()| Error::Protocol)?
            .push(name);
    }
    Ok(u)
}
impl Folder<'_> {
    fn export(&mut self, w: &Web<'_>, endpoint: &Url) -> ResultOf {
        w.check()?;
        let response = w
            .api
            .get(
                endpoint,
                &HeaderMap::new(),
                w.cookies().header_for(endpoint),
            )
            .map_err(|_| Error::Network)?;
        if response.status() != 200 {
            return Ok(());
        }
        let raw = crate::hostweb::read_text(response)?;
        let mut rows = raw.lines();
        let header = csv(rows.next().unwrap_or_default());
        let index = |name: &str| header.iter().position(|v| v == name);
        let (Some(name), Some(bytes), Some(target)) =
            (index("filename"), index("size"), index("url"))
        else {
            return Ok(());
        };
        for line in rows.take(self.options.max_items) {
            let fields = csv(line);
            let u = url(fields.get(target).ok_or(Error::Protocol)?)?;
            if u.host_str().and_then(routes::family) != Some(self.site) {
                return Err(Error::Protocol);
            }
            self.add(file(
                u,
                fields.get(name).map(String::as_str),
                fields.get(bytes).and_then(|s| s.parse().ok()),
            ));
        }
        Ok(())
    }
    pub(super) fn factory(&mut self, w: &mut Web<'_>) -> ResultOf {
        let key = leaf(&self.url).to_owned();
        if self.url.path().starts_with("/share/") {
            for code in key
                .replace("fi:", "")
                .split(',')
                .filter(|s| !s.is_empty())
                .take(self.options.max_items)
            {
                self.add(Entry::new(factory_url(code, None)?));
            }
            return Ok(());
        }
        w.seed_domain(self.site, "filefactory_relaunch", "seen");
        let mut target = self.url.clone();
        for page in 1..=self.options.max_pages {
            let p = get(w, &target)?;
            let b = &p.body;
            if !p.url.path().contains(&key) || b.contains("errorData") {
                return Err(Error::NotFound);
            }
            if b.contains("There are no files in this folder") {
                return Err(Error::Empty);
            }
            let before = self.items.len();
            if let Some(data) = next_data(b) {
                if data["requiresPassword"] == true {
                    return Err(Error::PasswordRequired);
                }
                self.package = Some(field(&data["folder"], "name").unwrap_or(&key).to_owned());
                for item in list(&data["files"])? {
                    let name = field(item, "disp_filename");
                    self.add(file(
                        factory_url(required(item, "viewhash")?, name)?,
                        name,
                        number(&item["size"]),
                    ));
                    if self.full() {
                        break;
                    }
                }
                if number(&data["pagination"]["pageCount"]).is_none_or(|n| n <= page as u64) {
                    break;
                }
                target.set_query(Some(&format!("page={}", page + 1)));
            } else {
                if page == 1 {
                    self.package = Some(
                        first(rx!(r"<h1>Files in\s*<span>([^<]+)"), b)
                            .map_or_else(|| key.clone(), decode),
                    );
                    let export = format!("/folder/{key}/?export=1");
                    if b.contains(&export) {
                        self.export(w, &join(&target, &export)?)?;
                        if !self.items.is_empty() {
                            break;
                        }
                    }
                }
                self.legacy(b)?;
                let max = first(rx!(r#"data-paginator-totalPages="(\d+)"#), b)
                    .and_then(|s| s.parse::<usize>().ok());
                if max.is_none_or(|n| n <= page) {
                    break;
                }
                target = join(
                    &self.url,
                    &format!(
                        "/folder/{key}/?sort=filename&order=ASC&show=100&page={}",
                        page + 1
                    ),
                )?;
            }
            if self.full() || self.items.len() == before {
                break;
            }
        }
        Ok(())
    }
    fn legacy(&mut self, body: &str) -> ResultOf {
        let mut ids = HashSet::new();
        for block in rx!(r#"<tr id="row_[a-z0-9]+">.*?</tr>"#)
            .find_iter(body)
            .map(|m| m.as_str())
            .chain(std::iter::once(body))
        {
            for c in rx!(r#"/file/([a-z0-9]+)(?:/([^"/<>]+))?"#).captures_iter(block) {
                if !ids.insert(c[1].to_owned()) {
                    continue;
                }
                let name = c.get(2).and_then(|m| url_name(m.as_str()));
                let bytes = if block.len() == body.len() {
                    None
                } else {
                    first(rx!(r"Size:\s*([\d.]+\s*[KMGT]B)"), block).and_then(|s| size(s, None))
                };
                self.add(file(
                    factory_url(&c[1], name.as_deref())?,
                    name.as_deref(),
                    bytes,
                ));
                if self.full() {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}
