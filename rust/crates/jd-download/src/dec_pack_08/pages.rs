use super::{
    Entry, Error, List, Page, Result, Site, Web, extract_href_urls, first, get, is_container, join,
    label, last, required, routes, rx, size, title, url_name, values,
};

pub(super) fn extract(out: &mut List<'_>, p: &Page, site: Site) -> Result<()> {
    let b = &p.body;
    match site {
        Site::Joy => joy(out, p),
        Site::Kind => kind(out, p),
        Site::Geeks => geeks(out, p),
        Site::Music => music(out, p),
        Site::Catholic => {
            out.title = Some(title(b).map_or_else(
                || p.url.path().replace('-', " "),
                |s| {
                    s.trim_end_matches("katholisch.de")
                        .trim_end_matches([' ', '-'])
                        .to_owned()
                },
            ));
            let link = first(rx!(r#"file\s*:\s*["'](https?://[^"']+\.m3u8[^"']*)"#), b)
                .ok_or(Error::NotFound)?;
            out.add(&p.url, link)
        }
        Site::LinkTo => {
            if b.contains("El Link No se encuentra o fue") {
                return Err(Error::NotFound);
            }
            out.add(
                &p.url,
                required(rx!(r#"["']iframe["']\s+src=["']([^"']+)"#), b)?,
            )
        }
        Site::Pork => {
            let link = first(
                rx!(r#"class=["']dwnl-btn["'][^>]*href=["'](https?://[^"']+)"#),
                b,
            );
            if link.is_none() && b.contains("http-equiv=\"refresh\"") {
                return Err(Error::NotFound);
            }
            out.add(&p.url, link.ok_or(Error::Protocol)?)
        }
        _ => Err(Error::Unsupported),
    }
}
fn joy(out: &mut List<'_>, p: &Page) -> Result<()> {
    out.title = title(&p.body).or_else(|| Some(p.url.path().to_owned()));
    let pics = values(
        rx!(r#"((?:https?:)?//[^/"'\s]+/pics/post/[^"'\s]*?\.(?:jpe?g|png|gif|webp|webm))"#),
        &p.body,
    );
    for raw in pics.chain(values(rx!(r#"data-src=["'](https://[^"']+)"#), &p.body)) {
        let mut u = join(&p.url, raw)?;
        out.push(Entry::new(u.clone()).with_referer(Some(p.url.clone())));
        for (from, to) in [("mp4", "webm"), ("webm", "mp4")] {
            if u.path().contains(&format!("/{from}/")) && u.path().ends_with(&format!(".{from}")) {
                let path = u
                    .path()
                    .replacen(&format!("/{from}/"), &format!("/{to}/"), 1);
                u.set_path(&format!(
                    "{}.{to}",
                    path.trim_end_matches(&format!(".{from}"))
                ));
                out.push(Entry::new(u).with_referer(Some(p.url.clone())));
                break;
            }
        }
        if out.full() {
            break;
        }
    }
    if out.items.is_empty() {
        if let Some(url) = first(
            rx!(r#"<iframe[^>]*role=["']img["'][^>]*src=["']([^"']+)"#),
            &p.body,
        ) {
            return out.add(&p.url, url);
        }
        if !p.body.contains("\"insertId\"")
            || p.body.contains("unsafe_ru.gif")
            || p.body.contains("Небезопасный контент")
        {
            return Err(Error::NotFound);
        }
        return Err(Error::Protocol);
    }
    Ok(())
}
fn kind(out: &mut List<'_>, p: &Page) -> Result<()> {
    let b = &p.body;
    if b.contains("Sorry, gallery not found") || b.contains("Video not found") {
        return Err(Error::NotFound);
    }
    match out.source.path() {
        "/girls.php" => {
            for u in extract_href_urls(b, &p.url) {
                if u.path() == "/gallery.php" && is_container(&u) {
                    out.push(Entry::new(u));
                }
            }
        }
        "/video.php" => out.add(
            &p.url,
            required(rx!(r#"(https?://vids\.kindgirls\.com/[^"'<>]+)"#), b)?,
        )?,
        _ => {
            let name = first(
                rx!(r#"(?:<h3>\s*<a href=["']/girls/[^>]+>|id=["']up_izq["']><h3>)([^<]+)"#),
                b,
            )
            .or_else(|| first(rx!(r"id=(\d+)"), out.source.as_str()))
            .ok_or(Error::Protocol)?;
            out.title = Some(format!("Kindgirls - {}", label(name)));
            for raw in values(rx!(r#"(https?://gals\.kindgirls\.com/[^"'<>]+)"#), b) {
                let full =
                    rx!(r"^(https?://[^/]+/[^/]+/[^/]+)/[^/]+/([^/+]+)$").replace_all(raw, "$1/$2");
                let u = join(&p.url, &full)?;
                let file = rx!(r"_(\d\.\w+)$")
                    .replace_all(last(&u), "_0$1")
                    .into_owned();
                out.push(Entry::new(u).with_name(Some(file)));
            }
        }
    }
    Ok(())
}
fn music(out: &mut List<'_>, p: &Page) -> Result<()> {
    if p.downloadable {
        return out.add(&p.url, p.url.as_str());
    }
    if p.body
        .contains("Unfortunately, due to large server expenses")
    {
        return Err(Error::AccountRequired);
    }
    if out.source.path().split('/').count() == 4 {
        out.title = Some(
            first(rx!(r"<h2>([^<]+)"), &p.body)
                .map_or_else(|| last(out.source).replace('-', " "), label),
        );
        for u in extract_href_urls(&p.body, &p.url) {
            if routes::kind(&u) == Some(Site::Music) && u.path().split('/').count() == 5 {
                out.push(Entry::new(u));
            }
        }
        if let Some(cover) = first(
            rx!(r#"href=["'](https?://[^"']+/folder\.\w+)["']\s+target=["']_blank"#),
            &p.body,
        ) {
            out.add(&p.url, cover)?;
        }
    } else {
        let links = values(
            rx!(r#"["'](https?://[^"']+)["']>\s*<span class=["']songDownloadLink"#),
            &p.body,
        )
        .collect::<Vec<_>>();
        let sizes = values(rx!(r"\((\d+\.\d{2} [KMG]B)\)"), &p.body).collect::<Vec<_>>();
        for (i, raw) in links.iter().enumerate() {
            let u = join(&p.url, raw)?;
            let name = url_name(last(&u));
            let bytes = sizes
                .get(i)
                .filter(|_| sizes.len() == links.len())
                .and_then(|s| size(s, None));
            out.push(Entry::new(u).with_name(name).with_size(bytes));
        }
    }
    Ok(())
}
pub(super) fn lite(w: &mut Web<'_>, out: &mut List<'_>, mut p: Page) -> Result<()> {
    if !p.url.path().starts_with("/download/") {
        let path = first(rx!(r"(/download/[\w-]+-\d+)"), &p.body).ok_or(Error::NotFound)?;
        p = get(w, &join(&p.url, path)?)?;
    }
    if first(rx!(r"(\d+) years ago"), &p.body)
        .and_then(|v| v.parse::<u64>().ok())
        .is_some_and(|v| v > 30)
    {
        return Err(Error::NotFound);
    }
    let name = title(&p.body).unwrap_or_else(|| p.url.path().trim_start_matches('/').to_owned());
    let name = rx!(r" Download$").replace_all(&name, "");
    out.title = Some(name.to_string());
    let links = values(rx!(r#"(/download/[\w+-]+/\d+)["']"#), &p.body).collect::<Vec<_>>();
    let sizes=values(rx!(r#"(?:text-muted d-block ml-auto|group-hover:text-primary transition-colors)["'][^>]*>([^<]+)"#),&p.body).collect::<Vec<_>>();
    for (i, path) in links.iter().enumerate() {
        let bytes = sizes
            .get(i)
            .filter(|_| sizes.len() == links.len())
            .and_then(|s| size(&format!("{s}B"), None));
        out.push(
            Entry::new(join(&p.url, path)?)
                .with_name(Some(format!("{name}_{}.apk", i + 1)))
                .with_size(bytes),
        );
    }
    Ok(())
}
fn geeks(out: &mut List<'_>, p: &Page) -> Result<()> {
    let b = &p.body;
    if !b.contains("report_a_bad_link.html") && !b.contains("/SoftwareApplication") {
        return Err(Error::NotFound);
    }
    let name = first(
        rx!(r"<strong>([^<]+)</strong>\s*<!-- Template: files_details_nav_next -->"),
        b,
    )
    .map_or_else(
        || last(out.source).trim_end_matches(".html").to_owned(),
        label,
    );
    out.title = Some(name.clone());
    let bytes = first(rx!(r#"itemprop=["']fileSize["'] content=["']([^"']+)"#), b)
        .and_then(|s| size(s, None));
    let mut only_mirrors = true;
    for c in
        rx!(r#"(mg/(get|getmirror)/[^"',<>]+,\d+\.html)(?:["']><strong>Download([^<]+)</strong>)?"#)
            .captures_iter(b)
    {
        let variant = c.get(3).map(|v| format!("_{}", label(v.as_str())));
        if variant.is_none() && c[1].ends_with(",1.html") {
            continue;
        }
        only_mirrors &= &c[2] == "getmirror";
        let u = join(&p.url, &format!("/{}", &c[1]))?;
        let file = format!("{name}_{}{}", last(&u), variant.unwrap_or_default());
        out.push(Entry::new(u).with_name(Some(file)).with_size(bytes));
    }
    if only_mirrors {
        out.items.truncate(1);
    }
    Ok(())
}
