use super::{
    Entry, Error, List, Method, Page, Result, Web, ajax, first, join, json, label, on_domain,
    parse_http_url, required, rx, values,
};

fn movie(out: &mut List<'_>, p: &Page, slug: &str) -> Result<()> {
    out.title = Some(
        slug.replace('-', " ")
            .replace("kostenlos auf deutsch", "")
            .trim()
            .to_owned(),
    );
    let mut trailers = vec![];
    let mut ads = false;
    for raw in values(rx!(r#"data-link=["']([^"']+)"#), &p.body) {
        let Some(u) = parse_http_url(raw, None) else {
            ads = true;
            continue;
        };
        if u.host_str().is_some_and(|h| on_domain(h, "youtube.com")) {
            trailers.push(u);
        } else {
            out.push(Entry::new(u));
        }
    }
    for raw in values(
        rx!(r#"<iframe[^>]+src=["'](https?://[^"']*/embed/download/[^"']+)"#),
        &p.body,
    ) {
        out.add(&p.url, raw)?;
    }
    if out.items.is_empty() {
        if ads {
            return Err(Error::NotFound);
        }
        for u in trailers {
            out.push(Entry::new(u));
        }
    }
    Ok(())
}
fn mirrors(
    w: &mut Web<'_>,
    out: &mut List<'_>,
    p: &Page,
    addr: &str,
    suffix: &str,
    filename: &str,
    budget: &mut usize,
) -> Result<()> {
    for block in values(rx!(r#"(<li id=["']Hoster_\d+["'].*?</li>)"#), &p.body) {
        if out.full() || *budget == 0 {
            break;
        }
        let host = required(rx!(r"Hoster_(\d+)"), block)?;
        let Some(id) =
            first(rx!(r"Mirror=(\d+)"), block).or_else(|| block.contains("1/1").then_some("1"))
        else {
            continue;
        };
        *budget -= 1;
        let path = format!("/aGET/Mirror/{addr}&Hoster={host}&Mirror={id}{suffix}");
        let response = ajax(w, &p.url, &path, Method::Get)?;
        let data = json(&response.body)?;
        let html = data["Stream"].as_str().ok_or(Error::Protocol)?;
        let link = required(rx!(r#"(?:href|src)\s*=\s*["']?([^"'\s>]+)"#), html)?;
        let u = join(&p.url, link)?;
        if u.path().starts_with("/redirect") && u.origin() == p.url.origin() {
            return Err(Error::CaptchaRequired);
        }
        out.push(Entry::new(u).with_name(Some(format!("{filename}.mp4"))));
    }
    Ok(())
}
pub(super) fn crawl(w: &mut Web<'_>, out: &mut List<'_>, p: &Page) -> Result<()> {
    if let Some(slug) = first(rx!(r"^/\d+-([\w-]+)\.html$"), p.url.path()) {
        return movie(out, p, slug);
    }
    let slug = required(rx!(r"/Stream/([\w-]+)\.html"), out.source.path())?;
    let addr = first(rx!(r"Addr=([\w%-]+)&"), &p.body).unwrap_or(slug);
    let name = first(
        rx!(r#"<h1><span style=["']display: inline-block["']>([^<]+)"#),
        &p.body,
    )
    .map_or_else(|| slug.to_owned(), label);
    out.title = Some(name.clone());
    let mut budget = out.options.max_pages;
    if !p.body.contains("SeasonSelection") {
        return mirrors(w, out, p, addr, "", &name, &mut budget);
    }
    let series = required(rx!(r"SeriesID=(\d+)"), &p.body)?;
    for c in rx!(r#"rel=["']([0-9,]+)["'][^>]*>Staffel (\d+)</option>"#).captures_iter(&p.body) {
        let season = &c[2];
        let pack = format!("{name} S{season:0>2}");
        out.title = Some(pack.clone());
        for ep in c[1].split(',').filter(|s| !s.is_empty()) {
            if out.full() || budget == 0 {
                return Ok(());
            }
            budget -= 1;
            let suffix = format!("&Season={season}&Episode={ep}");
            let path = format!("/aGET/MirrorByEpisode/?Addr={addr}&SeriesID={series}{suffix}");
            let page = ajax(w, &p.url, &path, Method::Get)?;
            mirrors(
                w,
                out,
                &page,
                addr,
                &suffix,
                &format!("{pack}E{ep:0>2}"),
                &mut budget,
            )?;
        }
    }
    out.title = Some(name);
    Ok(())
}
