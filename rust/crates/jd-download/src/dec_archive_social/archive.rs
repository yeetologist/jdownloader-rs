use super::{
    Entry, Error, State, Url, extract_href_urls, first, join, leaf, number, query, rows, rx,
    site_host, string,
};

pub(super) fn crawl(s: &mut State<'_>, url: &Url, p: &[&str]) -> Result<(), Error> {
    match p.first() {
        Some(&"web") => return wayback(s, url),
        Some(&"search") => return search(s, url),
        Some(&"view_archive.php") => {
            let page = s.get(url)?;
            s.package = query(url, "archive");
            let file = query(url, "file");
            for row in rx!(r"<tr[^>]*>.*?</tr>").find_iter(&page.body) {
                if let Some(link) = extract_href_urls(row.as_str(), url).into_iter().next()
                    && file.as_ref().is_none_or(|f| {
                        query(&link, "file").as_ref() == Some(f) || link.path().ends_with(f)
                    })
                {
                    let name = query(&link, "file").or_else(|| leaf(&link));
                    s.add(Entry::new(link).with_name(name));
                }
            }
            return Ok(());
        }
        _ => (),
    }
    let id = p.get(1).ok_or(Error::InvalidUrl)?;
    let data = s.json(&join(url, &format!("/metadata/{id}"))?)?;
    if data["is_dark"] == true {
        return Err(Error::Restricted);
    }
    if data.get("files").is_none() {
        return Err(Error::NotFound);
    }
    s.package = string(&data["metadata"]["title"]).or_else(|| Some((*id).to_owned()));
    let filter = percent_encoding::percent_decode_str(&p[2..].join("/"))
        .decode_utf8_lossy()
        .into_owned();
    let mut restricted = false;
    for file in rows(&data["files"]) {
        let Some(name) = file["name"].as_str() else {
            continue;
        };
        if !filter.is_empty()
            && name != filter
            && !name
                .strip_prefix(&filter)
                .is_some_and(|v| v.starts_with('/'))
        {
            continue;
        }
        if file["private"] == true || file["private"] == "true" {
            restricted = true;
            continue;
        }
        if name
            .split('/')
            .any(|v| matches!(v, "" | "." | "..") || v.contains('\\'))
        {
            continue;
        }
        let mut target = join(url, &format!("/download/{id}"))?;
        target
            .path_segments_mut()
            .map_err(|()| Error::InvalidUrl)?
            .extend(name.split('/'));
        let (dir, filename) = name.rsplit_once('/').map_or_else(
            || ((*id).to_owned(), name),
            |(d, n)| (format!("{id}/{d}"), n),
        );
        let mut entry = Entry::new(target)
            .with_name(Some(filename.to_owned()))
            .with_size(number(&file["size"]));
        if name != filter {
            entry = entry.with_subdir(Some(dir.clone())).with_package(Some(dir));
        }
        s.add(entry);
        if s.full() {
            break;
        }
    }
    if restricted && s.items.is_empty() {
        return Err(Error::AccountRequired);
    }
    Ok(())
}

fn search(s: &mut State<'_>, url: &Url) -> Result<(), Error> {
    let q = query(url, "query").ok_or(Error::InvalidUrl)?;
    s.package = Some(q.clone());
    let mut api = join(url, "/services/search/v1/scrape?fields=identifier")?;
    api.query_pairs_mut()
        .append_pair("q", &q)
        .append_pair("count", "1000");
    let mut next = api.clone();
    while s.more() {
        let data = s.json(&next)?;
        for item in rows(&data["items"]) {
            if let Some(id) = item["identifier"].as_str() {
                s.link(url, &format!("/details/{id}"));
            }
        }
        let Some(cursor) = data["cursor"].as_str().filter(|c| !c.is_empty()) else {
            break;
        };
        next = api.clone();
        next.query_pairs_mut().append_pair("cursor", cursor);
        if s.pages.contains(&next) {
            break;
        }
    }
    Ok(())
}

fn wayback(s: &mut State<'_>, url: &Url) -> Result<(), Error> {
    let Some(caps) = rx!(r"^/web/(\d+)([^/]*)/(.+)").captures(url.path()) else {
        return Err(Error::InvalidUrl);
    };
    if caps[2].ends_with('_') {
        s.add(Entry::new(url.clone()).with_name(leaf(url)));
        return Ok(());
    }
    let mut target = join(url, &format!("/web/{}if_/{}", &caps[1], &caps[3]))?;
    target.set_query(url.query());
    let page = s.get(&target)?;
    if page.downloadable {
        s.add(Entry::new(page.url.clone()).with_name(leaf(&page.url)));
        return Ok(());
    }
    s.package = Some(page.url.path().to_owned());
    for mut link in extract_href_urls(&page.body, &page.url) {
        if site_host(&link) != Some("web.archive.org") {
            continue;
        }
        if let Some(orig) = first(rx!(r"^/web/\d+\*?/(https?://.+)"), link.path()) {
            link.set_path(&format!("/web/{}if_/{orig}", &caps[1]));
        }
        let name = leaf(&link);
        s.add(Entry::new(link).with_name(name));
    }
    Ok(())
}
