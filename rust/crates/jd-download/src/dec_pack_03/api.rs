use super::{
    Entry, Error, HashSet, HeaderMap, HeaderValue, Page, Url, Value, Web, absolute, header, leaf,
    parse_http_url, referer_headers, rx,
};
use serde_json::json;

fn json(page: &Page) -> Result<Value, Error> {
    serde_json::from_str(&page.html).map_err(|_| Error::Protocol)
}
fn query(u: &Url, k: &str) -> Option<String> {
    u.query_pairs()
        .find(|(key, _)| key == k)
        .map(|(_, v)| v.into_owned())
}
fn name(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_owned)
}
pub(super) fn degoo(w: &mut Web<'_>, u: &Url) -> Result<(), Error> {
    let folder = leaf(u);
    w.package = Some(folder.to_owned());
    let mut params = json!({"HashValue":folder,"FileID":query(u,"ID"),"Limit":100,"JWT":null});
    let mut seen = HashSet::new();
    let endpoint = absolute("https://rest-api.degoo.com/shared")?;
    for _ in 0..w.options.max_pages {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        let data = json(&w.request(&endpoint, Some(params.to_string()), headers, true)?)?;
        let rows = data["Items"].as_array().ok_or(Error::Protocol)?;
        for row in rows {
            let Some(title) = name(&row["Name"]) else {
                continue;
            };
            let Some(id) = row["ID"].as_u64().filter(|i| *i > 0) else {
                continue;
            };
            let dir = row["IsContainer"].as_bool().ok_or(Error::Protocol)?;
            let host = if dir { "app" } else { "cloud" };
            let url = absolute(&format!("https://{host}.degoo.com/share/{folder}?ID={id}"))?;
            let entry = Entry::new(url);
            w.add(if dir {
                entry.with_subdir(Some(title))
            } else {
                entry
                    .with_package(Some(folder.to_owned()))
                    .with_name(Some(title))
                    .with_size(row["Size"].as_u64().filter(|n| *n > 0))
            });
            if w.full() {
                return Ok(());
            }
        }
        let Some(token) = name(&data["NextToken"]) else {
            break;
        };
        if rows.is_empty() || !seen.insert(token) {
            break;
        }
        params["NextToken"] = data["NextToken"].clone();
    }
    Ok(())
}
pub(super) fn dropden(w: &mut Web<'_>, u: &Url) -> Result<(), Error> {
    let api = absolute(&format!("https://dropden.com/{}.json", leaf(u)))?;
    let mut headers = referer_headers(u);
    let mut pass = None;
    let page = match w.request(&api, None, headers.clone(), true) {
        Err(Error::PasswordRequired) => {
            let p = w.options.password.as_ref().ok_or(Error::PasswordRequired)?;
            headers.insert(
                "x-download-pass",
                HeaderValue::from_str(p).map_err(|_| Error::PasswordRequired)?,
            );
            pass = Some(p.clone());
            w.request(&api, None, headers, true)?
        }
        other => other?,
    };
    if page.url.path() == "/" {
        return Err(Error::NotFound);
    }
    for row in json(&page)?["items"].as_array().ok_or(Error::Protocol)? {
        let url = row["url"]
            .as_str()
            .and_then(|s| parse_http_url(s, Some(&page.url)))
            .ok_or(Error::Protocol)?;
        w.add(
            Entry::new(url)
                .with_name(name(&row["metadata"]["name"]))
                .with_size(row["size"].as_u64())
                .with_password(pass.clone()),
        );
        if w.full() {
            break;
        }
    }
    Ok(())
}
pub(super) fn dropme(w: &mut Web<'_>, u: &Url) -> Result<(), Error> {
    let script = w.get(&absolute("https://dropmeafile.com/js/index.js")?)?;
    let base = rx!(r#""(https?://[^/"]+/dropmeafile)""#)
        .captures_iter(&script.html)
        .filter_map(|c| c.get(1))
        .map(|m| m.as_str())
        .find(|s| !s.contains("localhost"))
        .map_or("https://support2.lsdsoftware.com/dropmeafile", |s| s);
    let endpoint = absolute(&format!(
        "{base}/{}",
        u.fragment().ok_or(Error::InvalidUrl)?
    ))?;
    let page = w.get(&endpoint)?;
    for row in json(&page)?["files"].as_array().ok_or(Error::Protocol)? {
        let id = identifier(&row["id"])?;
        let mut url = page.url.clone();
        url.path_segments_mut()
            .map_err(|()| Error::Protocol)?
            .push(&id);
        w.add(Entry::new(url).with_name(name(&row["name"])));
        if w.full() {
            break;
        }
    }
    Ok(())
}
fn identifier(v: &Value) -> Result<String, Error> {
    name(v)
        .or_else(|| v.as_u64().map(|n| n.to_string()))
        .ok_or(Error::Protocol)
}
fn attachments(w: &mut Web<'_>, post: &Value, seen: &mut HashSet<String>) -> Result<(), Error> {
    for file in post["attachments"].as_array().into_iter().flatten() {
        if file["locked"] == true {
            continue;
        }
        let Some(key) = name(&file["storageKey"]) else {
            continue;
        };
        let mut variants = file["variants"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v["name"].as_str());
        let Some(variant) = variants
            .clone()
            .find(|s| s.to_ascii_lowercase().starts_with("original"))
            .or_else(|| variants.next())
        else {
            continue;
        };
        if !seen.insert(key.clone()) {
            continue;
        }
        let url = absolute(&format!("https://cdn.cum.st/media/{key}/{variant}"))?;
        let filename = name(&file["originalFilename"]).or_else(|| {
            Some(
                variant
                    .rsplit_once('.')
                    .map_or_else(|| key.clone(), |(_, ext)| format!("{key}.{ext}")),
            )
        });
        w.add(
            Entry::new(url)
                .with_name(filename)
                .with_size(file["bytes"].as_u64()),
        );
        if w.full() {
            break;
        }
    }
    Ok(())
}
pub(super) fn creator(w: &mut Web<'_>, u: &Url) -> Result<(), Error> {
    let caps = rx!(r"^/creators/([^/]+)/([\w:-]+)(?:/(post/\d+|dm/[\w-]+))?")
        .captures(u.path())
        .ok_or(Error::InvalidUrl)?;
    let service = caps.get(1).ok_or(Error::InvalidUrl)?.as_str();
    let id = caps.get(2).ok_or(Error::InvalidUrl)?.as_str();
    let base = format!("https://cum.st/api/v1/{service}/user/{id}");
    let profile = json(&w.get(&absolute(&format!("{base}/profile"))?)?)?;
    let label = format!(
        "{service} - {}",
        profile["name"]
            .as_str()
            .filter(|n| !n.is_empty())
            .map_or(id, str::trim)
    );
    let mut seen = HashSet::new();
    if let Some(path) = caps.get(3) {
        let post = json(&w.get(&absolute(&format!("{base}/{}", path.as_str()))?)?)?;
        w.package = Some(format!("{label} - {}", identifier(&post["id"])?));
        return attachments(w, &post, &mut seen);
    }
    w.package = Some(label);
    let key = if query(u, "tab").is_some_and(|s| s.eq_ignore_ascii_case("dms")) {
        "dms"
    } else {
        "posts"
    };
    let mut endpoint = absolute(&format!("{base}/{key}"))?;
    let mut filter = key == "dms";
    for (input, out) in [("q", "q"), ("pptype", "type"), ("ppsort", "sort")] {
        if let Some(value) = query(u, input).filter(|s| !s.is_empty()) {
            endpoint.query_pairs_mut().append_pair(out, &value);
            filter |= out != "sort";
        }
    }
    let page = query(u, "pppage")
        .or_else(|| query(u, "ppage"))
        .and_then(|v| v.parse::<usize>().ok());
    let start = query(u, "o")
        .and_then(|v| v.parse::<usize>().ok())
        .or_else(|| page.map(|p| p.saturating_sub(1).saturating_mul(50)));
    let (mut offset, single) = start.map_or((0, false), |n| (n, true));
    for _ in 0..w.options.max_pages {
        let mut api = endpoint.clone();
        api.query_pairs_mut()
            .append_pair("n", "50")
            .append_pair("o", &offset.to_string());
        let data = json(&w.get(&api)?)?;
        let posts = data[key].as_array().ok_or(Error::Protocol)?;
        if posts.is_empty() && w.items.is_empty() && !filter {
            return Err(Error::NotFound);
        }
        for summary in posts {
            let kind = if key == "dms" { "dm" } else { "post" };
            let mut detail = absolute(&format!("{base}/{kind}"))?;
            detail
                .path_segments_mut()
                .map_err(|()| Error::Protocol)?
                .push(&identifier(&summary["id"])?);
            let post = json(&w.get(&detail)?)?;
            attachments(w, &post, &mut seen)?;
            if w.full() {
                return Ok(());
            }
        }
        if posts.len() < 50 || single {
            break;
        }
        offset = offset.saturating_add(posts.len());
    }
    Ok(())
}
