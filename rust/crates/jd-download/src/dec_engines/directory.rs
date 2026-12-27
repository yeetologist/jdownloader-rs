use super::{
    Context, Entry, Error, HashSet, Kind, Output, Url, Value, decode, dedupe_entries, first,
    parse_http_url, rx, safe_component, sanitize_subdir, site_host, size, url_name,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use percent_encoding::percent_decode_str;

pub(super) fn crawl(
    ctx: &mut Context<'_>,
    url: &Url,
    kind: Kind,
    out: &mut Output,
) -> Result<(), Error> {
    let page = ctx.fetch(url, Some(url), None)?;
    if let Some(file) = page.file {
        out.items.push(file);
        return Ok(());
    }
    if page.target.is_some() {
        return Err(Error::Restricted);
    }
    let path = folder_path(&page.url, &page.text, kind);
    out.package = path
        .as_deref()
        .and_then(|s| s.rsplit('/').next())
        .and_then(safe_component);
    if kind == Kind::Drive {
        return drive(ctx, &page.url, path.as_deref(), out);
    }
    let html = &page.text;
    for row in rx!(r"<tr\b.*?</tr>").find_iter(html) {
        ctx.check()?;
        let row = row.as_str();
        let raw = first(rx!(r#"\bhref\s*=\s*["']([^"']+)"#), row)
            .or_else(|| first(rx!(r#"<span\s+class=["']name["'][^>]*>\s*([^<]+)"#), row));
        let amount = first(rx!(r#"data-size=["'](\d+)"#), row).or_else(|| {
            first(
                rx!(r#"<td[^>]*>\s*(\d+(?:\.\d+)?\s*[kmgt]?i?b?|-|&mdash;)\s*(?:&nbsp;)?\s*</td>"#),
                row,
            )
        });
        if let (Some(raw), Some(amount)) = (raw, amount) {
            add(out, &page.url, raw, amount, path.as_deref());
        }
    }
    for c in rx!(
        r#"<a\s+href=["']([^"']+)["'][^>]*>[^<]*</a>[ \t]+[^\r\n<]*?[ \t]+(\d+|-)[ \t]*(?:\r?\n|$)"#
    )
    .captures_iter(html)
    {
        if let (Some(raw), Some(amount)) = (c.get(1), c.get(2)) {
            add(
                out,
                &page.url,
                raw.as_str(),
                amount.as_str(),
                path.as_deref(),
            );
        }
    }
    if matches!(site_host(url), Some("high-way.me" | "dwld.link")) {
        filter_highway(url, &mut out.items);
    }
    Ok(())
}

fn filter_highway(url: &Url, items: &mut Vec<Entry>) {
    if url
        .host_str()
        .is_some_and(|s| rx!(r"^torrent(?:archiv)?\.").is_match(s))
        && rx!(r"^/dlt/[a-z0-9]+/$").is_match(url.path())
    {
        items.retain(|e| {
            !e.name
                .as_deref()
                .is_some_and(|n| rx!(r"^(?:[a-f0-9]{40}|[a-f0-9]{64})\.zip$").is_match(n))
        });
    }
    let usable = |e: &Entry| !rx!(r"/__ADMIN__/$").is_match(e.url.path());
    if items.iter().any(usable) {
        items.retain(usable);
    }
}

fn folder_path(url: &Url, html: &str, kind: Kind) -> Option<String> {
    let raw = first(rx!(r"<(?:title|h\d)>\s*Index of\s*(/[^<]*)"), html)
        .map_or_else(|| url.path(), str::trim);
    let path = percent_decode_str(raw).decode_utf8_lossy();
    if kind == Kind::Drive {
        let folder = rx!(r"^/\d+:/").replace_all(&path, "");
        return sanitize_subdir(if path.ends_with('/') {
            &folder
        } else {
            folder.rsplit_once('/')?.0
        });
    }
    if matches!(site_host(url), Some("high-way.me" | "dwld.link")) {
        let stripped=rx!(r"^/(?:torrent/(?:[a-f0-9]{40}/|[a-f0-9]{64}/)?|usenet/(?:incomplete/)?(?:[^/]+/)?|dl(?:u|t|\d+)/)").replace_all(&path,"");
        if let Some(root) = first(rx!(r"^/dl(?:u|t|\d+)/([a-z0-9]+)/"), url.path())
            && stripped.trim_start_matches('/').split('/').next() != Some(root)
        {
            return sanitize_subdir(&format!("{root}/{stripped}"));
        }
        return sanitize_subdir(&stripped);
    }
    sanitize_subdir(&decode(&path))
}

fn add(out: &mut Output, base: &Url, raw: &str, amount: &str, path: Option<&str>) {
    let Some(url) = parse_http_url(raw, Some(base)) else {
        return;
    };
    if url.origin() != base.origin()
        || url.path() == base.path()
        || !url.path().starts_with(base.path())
        || raw.starts_with("../")
    {
        return;
    }
    let folder = url.path().ends_with('/') || matches!(amount, "-" | "&mdash;");
    let name = url
        .path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .and_then(url_name);
    let bytes = (!folder)
        .then(|| size(&format!("{amount}B"), Some(false)))
        .flatten();
    let subdir = if folder {
        Some(format!(
            "{}/{}",
            path.map_or("", |s| s),
            name.as_deref().map_or("", |s| s)
        ))
    } else {
        path.map(str::to_owned)
    };
    out.items.push(
        Entry::new(url)
            .with_name(name)
            .with_size(bytes)
            .with_subdir(subdir)
            .with_referer(Some(base.clone())),
    );
}

fn drive(
    ctx: &mut Context<'_>,
    url: &Url,
    path: Option<&str>,
    out: &mut Output,
) -> Result<(), Error> {
    let mut token = String::new();
    let mut seen = HashSet::new();
    let mut old = false;
    for index in 0..ctx.options.max_pages {
        let page = loop {
            let body = if old {
                (
                    "application/x-www-form-urlencoded",
                    url::form_urlencoded::Serializer::new(String::new())
                        .append_pair("password", "")
                        .append_pair("page_index", &index.to_string())
                        .append_pair("page_token", &token)
                        .finish(),
                )
            } else {
                ("application/json",serde_json::json!({"q":"","password":null,"page_index":index,"page_token":token}).to_string())
            };
            match ctx.fetch(url, Some(url), Some(body)) {
                Err(Error::Protocol) if index == 0 && !old => old = true,
                result => break result?,
            }
        };
        if let Some(file) = page.file {
            out.items.push(file);
            break;
        }
        let json = listing(&page.text)?;
        let files = json
            .pointer("/data/files")
            .or_else(|| json.get("files"))
            .and_then(Value::as_array)
            .map_or_else(|| std::slice::from_ref(&json), Vec::as_slice);
        if files.is_empty() {
            break;
        }
        out.items
            .extend(files.iter().filter_map(|f| drive_entry(url, path, f)));
        out.items = dedupe_entries(std::mem::take(&mut out.items));
        let Some(next) = json["nextPageToken"].as_str().filter(|s| !s.is_empty()) else {
            break;
        };
        if out.items.len() >= ctx.options.max_items || !seen.insert(next.to_owned()) {
            break;
        }
        next.clone_into(&mut token);
    }
    Ok(())
}

fn listing(text: &str) -> Result<Value, Error> {
    let text = text.trim();
    if text.starts_with('{') {
        return serde_json::from_str(text).map_err(|_| Error::Protocol);
    }
    let reversed: String = text.chars().rev().collect();
    let encoded = reversed
        .get(24..reversed.len().saturating_sub(20))
        .ok_or(Error::AccountRequired)?;
    let raw = STANDARD
        .decode(encoded)
        .map_err(|_| Error::AccountRequired)?;
    serde_json::from_slice(&raw).map_err(|_| Error::Protocol)
}

fn drive_entry(base: &Url, path: Option<&str>, file: &Value) -> Option<Entry> {
    let raw = file["name"].as_str()?;
    let name = safe_component(raw)?;
    let folder = file["mimeType"].as_str()?.ends_with(".folder");
    let mut url = base.clone();
    if folder || base.path().ends_with('/') {
        url.path_segments_mut().ok()?.pop_if_empty().push(raw);
        if folder {
            url.path_segments_mut().ok()?.push("");
        }
    }
    let bytes = file["size"]
        .as_u64()
        .or_else(|| file["size"].as_str()?.parse().ok());
    let subdir = if folder {
        Some(format!("{}/{name}", path.map_or("", |s| s)))
    } else {
        path.map(str::to_owned)
    };
    Some(
        Entry::new(url)
            .with_name(Some(name))
            .with_size(bytes)
            .with_subdir(subdir)
            .with_referer(Some(base.clone())),
    )
}
