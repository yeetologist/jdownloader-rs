use super::{
    Context, Entry, Error, HashSet, Kind, Output, Url, Value, decode, dedupe_entries, first,
    parse_http_url, rx, safe_component, size, url_name,
};

pub(super) fn crawl(
    ctx: &mut Context<'_>,
    url: &Url,
    kind: Kind,
    out: &mut Output,
) -> Result<(), Error> {
    if kind == Kind::Thread {
        return thread(ctx, url, out);
    }
    let mut current = url.clone();
    let mut seen = HashSet::new();
    for _ in 0..ctx.options.max_pages {
        if !seen.insert(current.clone()) {
            break;
        }
        let page = ctx.get(&current)?;
        let html = &page.text;
        if out.package.is_none() {
            out.package = first(rx!(r"<header>\s*<h\d+>\s*([^<]+)"), html)
                .or_else(|| first(rx!(r"<title>\s*([^<]+)"), html))
                .and_then(|s| safe_component(&decode(s)));
        }
        out.items.extend(rx!(r#"<div\s+class=["'](?:file|uploadDetails|[^"']*postContainer[^"']*)["'][^>]*>.*?</div"#).find_iter(html).filter_map(|m|upload(&page.url,m.as_str())));
        out.items = dedupe_entries(std::mem::take(&mut out.items));
        if url.path().contains("/res/") || out.items.len() >= ctx.options.max_items {
            break;
        }
        let Some(next) = rx!(r"<form\b.*?</form>")
            .find_iter(html)
            .map(|m| m.as_str())
            .find(|s| rx!(r#"value=["']Next["']"#).is_match(s))
            .and_then(|s| first(rx!(r#"action=["']([^"']+)"#), s))
            .and_then(|s| parse_http_url(s, Some(&page.url)))
            .filter(|u| u.origin() == url.origin())
        else {
            break;
        };
        current = next;
    }
    Ok(())
}

fn upload(base: &Url, html: &str) -> Option<Entry> {
    let href = first(
        rx!(r#"href\s*=\s*["']([^"']*/(?:src/\d+(?:-\d+)?\.|\.media/)[^"']+)["']"#),
        html,
    )?;
    let url = parse_http_url(href, Some(base))?;
    let original = first(rx!(r#"["']postfilename["']\s*>\s*([^<]+)"#), html)
        .or_else(|| first(rx!(r#"download\s*=\s*["']([^"']+)"#), html));
    let id = url.path_segments()?.next_back()?.rsplit_once('.')?.0;
    let name = original.map(|s| format!("{id}_{}", decode(s)));
    let bytes = first(
        rx!(r#"(?:>\s*\(|sizeLabel["']\s*>)\s*([\d.]+\s*[KGTBM]{1,2})"#),
        html,
    )
    .and_then(|v| size(v, Some(false)));
    Some(
        Entry::new(url)
            .with_name(name)
            .with_size(bytes)
            .with_referer(Some(base.clone())),
    )
}

fn thread(ctx: &mut Context<'_>, url: &Url, out: &mut Output) -> Result<(), Error> {
    let id = url
        .path_segments()
        .and_then(|mut s| s.next_back())
        .and_then(|s| s.strip_suffix(".html"))
        .ok_or(Error::InvalidUrl)?;
    let api = url
        .join(&format!("{id}.json"))
        .map_err(|_| Error::InvalidUrl)?;
    let page = ctx.get(&api)?;
    if page.url.path().ends_with("disclaimer.html") {
        return Err(Error::Restricted);
    }
    let data: Value = serde_json::from_str(&page.text).map_err(|_| Error::Protocol)?;
    out.package = data["boardName"]
        .as_str()
        .and_then(|s| safe_component(&format!("8chan.moe - {s} - {id}")));
    let replies = data["posts"].as_array().into_iter().flatten();
    for post in std::iter::once(&data).chain(replies) {
        for f in post["files"].as_array().into_iter().flatten() {
            let Some(file) = f["path"]
                .as_str()
                .and_then(|s| parse_http_url(s, Some(&api)))
            else {
                continue;
            };
            let name = f["originalName"]
                .as_str()
                .and_then(safe_component)
                .or_else(|| url_name(file.path_segments()?.next_back()?));
            out.items.push(
                Entry::new(file)
                    .with_name(name)
                    .with_size(f["size"].as_u64())
                    .with_referer(Some(url.clone())),
            );
        }
    }
    Ok(())
}
