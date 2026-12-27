use super::{
    Entry, Error, HashSet, List, Method, Page, Result, Value, Web, ajax, extract_href_urls,
    extract_plaintext_urls, first, get, is_container, join, json, label, last, og, required, rx,
    site_host, values,
};

pub(super) fn jump(w: &mut Web<'_>, out: &mut List<'_>, p: &Page) -> Result<()> {
    if p.body.contains("Folder Not Found")
        || p.body
            .contains("The folder you are looking for does not exist")
    {
        return Err(Error::NotFound);
    }
    let root = required(rx!(r"^/(?:folder|b)/([a-z0-9]+)"), p.url.path())?;
    out.title = og(&p.body)
        .or_else(|| {
            first(
                rx!(r#"id=["']bucket_name_header["'][^>]*data-gridname=["']([^"']+)"#),
                &p.body,
            )
            .map(label)
        })
        .or_else(|| Some(last(&p.url).to_owned()));
    let mut seen = HashSet::new();
    let mut html = p.body.clone();
    for page in 1..=out.options.max_pages {
        let before = seen.len();
        for tag in values(
            rx!(r#"(<li[^>]*class=["'][^"']*(?:file|bucket-li)[^>]*>)"#),
            &html,
        ) {
            let Some(id) = first(rx!(r#"data-id=["']([a-z0-9]+)["']"#), tag) else {
                continue;
            };
            if !seen.insert(id.to_owned()) {
                continue;
            }
            if rx!(r#"data-type=["'](?:folder|bucket)["']"#).is_match(tag) {
                out.add(&p.url, &format!("/folder/{root}/{id}"))?;
            } else {
                let name = first(rx!(r#"data-gridname=["']([^"']+)"#), tag).map(label);
                let bytes = first(rx!(r#"data-size=["'](\d+)"#), tag).and_then(|s| s.parse().ok());
                out.push(
                    Entry::new(join(&p.url, &format!("/share/{id}"))?)
                        .with_name(name)
                        .with_size(bytes),
                );
            }
            if out.full() {
                return Ok(());
            }
        }
        if seen.len() - before < 100 || page == out.options.max_pages {
            break;
        }
        let data = json(&ajax(w, &p.url, &format!("?page={}", page + 1), Method::Get)?.body)?;
        if data["status"] != 1 {
            break;
        }
        data["items"]
            .as_str()
            .unwrap_or_default()
            .clone_into(&mut html);
    }
    Ok(())
}
pub(super) fn forum(w: &mut Web<'_>, out: &mut List<'_>, mut p: Page) -> Result<()> {
    out.title = og(&p.body);
    for page in 1..=out.options.max_pages {
        let before = out.items.len();
        for c in rx!(
            r#"<a class=["']file-preview js-lbImage["'] href=["']/attachments/([^"']+)\.(\d+)/"#
        )
        .captures_iter(&p.body)
        {
            let u = join(out.source, &format!("/attachments/{}.{}/", &c[1], &c[2]))?;
            out.push(Entry::new(u).with_name(Some(format!("{}-{}", &c[2], &c[1]))));
        }
        for s in values(
            rx!(r#"<img src=["'][^"']*/attachments/([^"']+)/["']"#),
            &p.body,
        ) {
            out.push(
                Entry::new(join(out.source, &format!("/attachments/{s}/"))?)
                    .with_name(Some(label(s))),
            );
        }
        for s in values(
            rx!(r#"<a href=["']([^"']+)["'][^>]*class=["']link"#),
            &p.body,
        ) {
            out.add(&p.url, s)?;
        }
        if page == out.options.max_pages || out.full() || out.items.len() == before {
            break;
        }
        match get(w, &join(out.source, &format!("page-{}", page + 1))?) {
            Ok(next) => p = next,
            Err(Error::NotFound) => break,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
pub(super) fn manga(w: &mut Web<'_>, out: &mut List<'_>, p: &Page) -> Result<()> {
    if p.body.contains("error-404 not-found") {
        return Err(Error::NotFound);
    }
    let slug = required(rx!(r"/manga/([^/]+)/"), out.source.path())?;
    if let Some(ch) = first(rx!(r"/chapter-([0-9-]+)"), out.source.path()) {
        let name = first(
            rx!(r#"<font color=["']white["']>([^<]+) Chapter \d+"#),
            &p.body,
        )
        .unwrap_or(slug);
        let pack = format!("{}_{ch}", label(name));
        out.title = Some(pack.clone());
        let links = values(
            rx!(r#"id=["']image-\d+["'][^>]*data-src=["']\s*(https?://[^"'<>]+)"#),
            &p.body,
        )
        .collect::<Vec<_>>();
        let width = links.len().to_string().len();
        for (i, link) in links.iter().enumerate() {
            let u = join(&p.url, link)?;
            let ext = last(&u).rsplit_once('.').map_or("jpg", |v| v.1);
            let file = format!("{pack}_{:0width$}.{ext}", i + 1);
            out.push(Entry::new(u).with_name(Some(file)));
        }
    } else {
        let chapters = ajax(
            w,
            &p.url,
            &format!("/manga/{slug}/ajax/chapters/"),
            Method::Post(String::new()),
        )?;
        for u in extract_plaintext_urls(&chapters.body, Some(&p.url))
            .into_iter()
            .chain(extract_href_urls(&chapters.body, &p.url))
        {
            if u.origin() == p.url.origin()
                && u.path().starts_with(&format!("/manga/{slug}/chapter-"))
                && is_container(&u)
            {
                out.push(Entry::new(u));
            }
        }
    }
    Ok(())
}
fn book(out: &mut List<'_>, md5: &str, metadata: &Value) -> Result<()> {
    if !rx!(r"^[a-f0-9]{32}$").is_match(md5) {
        return Err(Error::Protocol);
    }
    let u = join(out.source, &format!("/ads.php?md5={md5}"))?;
    let name = metadata["locator"].as_str().map(|s| {
        let file = s
            .rsplit('\\')
            .next()
            .filter(|v| !v.is_empty())
            .unwrap_or(md5);
        let ext = metadata["extension"].as_str().unwrap_or_default();
        if ext.is_empty() || file.ends_with(&format!(".{ext}")) {
            file.to_owned()
        } else {
            format!("{file}.{ext}")
        }
    });
    let bytes = metadata["filesize"]
        .as_u64()
        .or_else(|| metadata["filesize"].as_str()?.parse().ok());
    out.push(Entry::new(u).with_name(name).with_size(bytes));
    Ok(())
}
fn library_api(w: &mut Web<'_>, out: &mut List<'_>, kind: &str, id: &str) -> Result<()> {
    let api = join(
        out.source,
        &format!("/json.php?object={kind}&addkeys=*&ids={id}"),
    )?;
    let data = json(&get(w, &api)?.body)?;
    if data.get("error").is_some() || data[id].is_null() {
        return Err(Error::NotFound);
    }
    let row = &data[id];
    match kind {
        "s" => {
            for key in row["editions"].as_object().ok_or(Error::Protocol)?.keys() {
                out.add(out.source, &format!("/edition.php?id={key}"))?;
            }
        }
        "e" => {
            for file in row["files"]
                .as_object()
                .filter(|m| !m.is_empty())
                .ok_or(Error::NotFound)?
                .values()
            {
                book(out, file["md5"].as_str().ok_or(Error::Protocol)?, file)?;
            }
        }
        _ => book(out, row["md5"].as_str().ok_or(Error::Protocol)?, row)?,
    }
    Ok(())
}
pub(super) fn library(w: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let u = out.source;
    w.seed_domain(site_host(u).ok_or(Error::InvalidUrl)?, "lang", "en");
    if let Some(c) = rx!(r"/(edition|series|file)\.php\?id=(\d+)").captures(u.as_str()) {
        return library_api(w, out, &c[1][..1].to_ascii_lowercase(), &c[2]);
    }
    let hash = rx!(r"(?:[?&]md5=|/ads)([a-f0-9]{32})");
    let md5 = first(hash, u.as_str());
    if let Some(s) = md5
        && u.path() != "/book/index.php"
    {
        return book(out, s, &Value::Null);
    }
    let p = get(w, u)?;
    if rx!(r"entry not found in the database").is_match(&p.body) {
        return Err(Error::NotFound);
    }
    if p.downloadable {
        return out.add(u, p.url.as_str());
    }
    if let Some(raw) = first(
        rx!(r#"id=["']download["']>\s*<h2><a href=["'](https?://[^"']+)"#),
        &p.body,
    ) {
        return out.add(&p.url, raw);
    }
    let s = md5
        .or_else(|| first(hash, &p.body))
        .ok_or(Error::NotFound)?;
    let name = first(
        rx!(r"Title:\s*</font>\s*</nobr>\s*</td>\s*<td[^>]*>\s*<b>\s*<a[^>]*>\s*([^<]+)"),
        &p.body,
    )
    .map(label);
    let ext = first(
        rx!(r"Extension:\s*</font>\s*</nobr>\s*</td>\s*<td>\s*([^<]+)"),
        &p.body,
    );
    let bytes = first(rx!(r"\(\s*(\d+)\s*bytes\s*\)"), &p.body);
    book(
        out,
        s,
        &serde_json::json!({"locator":name,"extension":ext,"filesize":bytes}),
    )
}
