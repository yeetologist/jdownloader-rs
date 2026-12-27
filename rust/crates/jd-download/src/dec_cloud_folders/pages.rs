use super::{
    Error, HeaderMap, HeaderValue, List, Method, Page, Result, Url, Value, Web, checked, data,
    decode, first, get, id, json, number, param, parse, parse_http_url, rows, rx, site_host,
    string, unescape,
};
use crate::hostweb::text::size;

fn locked(html: &str) -> bool {
    rx!(r#"(?i)(name=["']password["']|passwordRequired|incorrectPassword|password_required|/sm/auth)"#).is_match(html)
}
fn unlock(web: &mut Web<'_>, u: &Url, out: &List<'_>) -> Result<Page> {
    let p = web.page(Method::Get, u)?;
    if !locked(&p.body) {
        return checked(p);
    }
    let pass = out
        .options
        .password
        .as_ref()
        .ok_or(Error::PasswordRequired)?;
    let mut target = p.url.clone();
    let mut form = url::form_urlencoded::Serializer::new(String::new());
    form.append_pair("password", pass);
    match site_host(u) {
        Some("dropbox.com") => {
            target = parse("https://www.dropbox.com/sm/auth")?;
            let content = first(rx!(r#""content_id"\s*:\s*"([^"]+)""#), &p.body)
                .or_else(|| first(rx!(r#"content_id=([^&"]+)"#), p.url.as_str()))
                .ok_or(Error::PasswordRequired)?;
            form.append_pair("content_id", content)
                .append_pair("url", u.path())
                .append_pair("is_xhr", "true");
            cookie(web, &target, &mut form);
        }
        Some("allsync.com") => {
            if let Some(action) = first(rx!(r#"<form[^>]+action=["']([^"']+)"#), &p.body) {
                target = p.url.join(&decode(action)).map_err(|_| Error::Protocol)?;
            }
            if let Some(token) = first(rx!(r#"name="requesttoken"\s+value="([^"]+)""#), &p.body) {
                form.append_pair("requesttoken", token);
            }
        }
        Some("box.com") => (),
        _ => return Err(Error::PasswordRequired),
    }
    if target.origin() != u.origin()
        && !(site_host(u) == Some("dropbox.com") && target.host_str() == Some("www.dropbox.com"))
    {
        return Err(Error::Restricted);
    }
    let mut reply = web.page(Method::Post(form.finish()), &target)?;
    if site_host(u) == Some("dropbox.com") && reply.status == 200 {
        reply = web.page(Method::Get, u)?;
    }
    if locked(&reply.body) || reply.status == 403 {
        return Err(Error::PasswordRequired);
    }
    checked(reply)
}
pub(super) fn allsync(web: &mut Web<'_>, u: &Url, out: &mut List<'_>) -> Result<()> {
    unlock(web, u, out)?;
    super::dav::list(u, out)
}
fn embedded(body: &str, marker: &str) -> Result<Value> {
    if let Ok(v) = json(body) {
        return Ok(v);
    }
    let (_, tail) = body.split_once(marker).ok_or(Error::Protocol)?;
    let start = tail.find('{').ok_or(Error::Protocol)?;
    serde_json::Deserializer::from_str(&tail[start..])
        .into_iter()
        .next()
        .ok_or(Error::Protocol)?
        .map_err(|_| Error::Protocol)
}
pub(super) fn boxed(web: &mut Web<'_>, u: &Url, out: &mut List<'_>) -> Result<()> {
    if u.path().contains("/file/") {
        out.add(u.clone(), None, None, None);
        return Ok(());
    }
    let base = u.path().split("/folder/").next().ok_or(Error::InvalidUrl)?;
    let mut page = u.clone();
    while out.page() {
        let p = unlock(web, &page, out)?;
        let root = embedded(&p.body, "Box.postStreamData")?;
        let shared = &root["/app-api/enduserapp/shared-item"];
        if shared["itemType"] == "file" {
            let mut file = u.clone();
            file.set_path(&format!("{base}/file/{}", id(&shared["itemID"])?));
            out.add(
                file,
                string(&shared["name"]),
                number(&shared["itemSize"]),
                None,
            );
            break;
        }
        let folder = &root["/app-api/enduserapp/shared-folder"];
        out.title = string(&folder["currentFolderName"]);
        for item in rows(&folder["items"])? {
            if !out.more() {
                break;
            }
            let kind = id(&item["type"])?;
            if !matches!(kind.as_str(), "file" | "folder") {
                continue;
            }
            let mut url = u.clone();
            url.set_path(&format!("{base}/{kind}/{}", id(&item["id"])?));
            out.add(
                url,
                string(&item["name"]),
                number(&item["itemSize"]),
                out.title.clone(),
            );
        }
        if number(&folder["pageCount"]).unwrap_or(1) <= out.pages as u64 {
            break;
        }
        page.set_query(Some(&format!("page={}", out.pages + 1)));
    }
    Ok(())
}

pub(super) fn ice(web: &mut Web<'_>, u: &Url, out: &mut List<'_>) -> Result<()> {
    let p = get(web, u)?;
    let name = first(rx!(r#"Filename\s*</p>\s*<p[^>]*>\s*([^<]+)"#), &p.body).map(decode);
    if let Some(folder) = first(rx!(r"downloadFolderZip\(([^)]+)\)"), &p.body) {
        out.title = name;
        let mut pending = vec![(folder.to_owned(), out.title.clone().unwrap_or_default())];
        let mut seen = std::collections::HashSet::new();
        while let Some((key, path)) = pending.pop() {
            if !seen.insert(key.clone()) {
                continue;
            }
            if !out.page() {
                break;
            }
            let mut api =
                parse("https://icedrive.net/API/Internal/V1/?request=collection&type=public")?;
            api.query_pairs_mut()
                .append_pair("folderId", key.trim_matches(['\'', '"']))
                .append_pair("sess", "1");
            let v = data(web, &api)?;
            if v["error"] == true {
                return Err(Error::NotFound);
            }
            for item in rows(&v["data"])? {
                if !out.more() {
                    break;
                }
                let key = id(&item["id"])?;
                let filename = id(&item["filename"])?;
                if item["isFolder"] == true || item["isFolder"] == 1 {
                    pending.push((key, format!("{path}/{filename}")));
                } else {
                    out.add(
                        parse(&format!("https://icedrive.net/file/{key}"))?,
                        Some(filename),
                        number(&item["filesize"]),
                        Some(path.clone()),
                    );
                }
            }
        }
    } else {
        let key = first(rx!(r"previewItem\('([^']+)'"), &p.body).ok_or(Error::NotFound)?;
        let bytes =
            first(rx!(r"Size\s*</p>\s*<p[^>]*>\s*([^<]+)"), &p.body).and_then(|s| size(s, None));
        out.add(
            parse(&format!("https://icedrive.net/file/{key}"))?,
            name,
            bytes,
            None,
        );
    }
    Ok(())
}

pub(super) fn stack(web: &mut Web<'_>, u: &Url, out: &mut List<'_>) -> Result<()> {
    let p = web.page(Method::Get, u)?;
    if p.url.path().contains("/login") || locked(&p.body) {
        return Err(Error::PasswordRequired);
    }
    let p = checked(p)?;
    let token =
        first(rx!(r#"name="csrf-token"\s+content="([^"]+)""#), &p.body).ok_or(Error::Protocol)?;
    let mut headers = HeaderMap::new();
    for key in ["csrf-token", "x-csrf-token"] {
        headers.insert(
            key,
            HeaderValue::from_str(token).map_err(|_| Error::Protocol)?,
        );
    }
    headers.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    headers.insert(
        "omit-authentication-header",
        HeaderValue::from_static("true"),
    );
    let share = &u.path()[3..];
    let dir = param(u, "dir").unwrap_or_else(|| "/".to_owned());
    out.title = Some(
        dir.rsplit('/')
            .find(|s| !s.is_empty())
            .unwrap_or(share)
            .to_owned(),
    );
    while out.page() {
        let mut api=u.join(&format!("/public-share/{share}/list?public=true&token={share}&type=folder&limit=50&sortBy=default&order=asc&query=")).map_err(|_|Error::Protocol)?;
        api.query_pairs_mut()
            .append_pair("dir", &dir)
            .append_pair("offset", &((out.pages - 1) * 50).to_string());
        let v = json(&checked(web.page_with_headers(Method::Get, &api, &headers)?)?.body)?;
        let nodes = if v.get("fileId").is_some() {
            std::slice::from_ref(&v)
        } else {
            rows(&v["nodes"])?.as_slice()
        };
        for item in nodes {
            if !out.more() {
                break;
            }
            let key = id(&item["fileId"])?;
            let path = id(&item["path"])?;
            let (parent, name) = path.rsplit_once('/').unwrap_or(("", &path));
            let target = if item["mimetype"] == "httpd/unix-directory" {
                let mut folder = u.clone();
                folder.set_query(None);
                folder
                    .query_pairs_mut()
                    .append_pair("dir", &path)
                    .append_pair("node-id", &key);
                folder
            } else {
                parse(&format!("https://stackstorage.com/fileid/{key}"))?
            };
            out.add(
                target,
                Some(name.to_owned()),
                number(&item["fileSize"]),
                Some(parent.to_owned()),
            );
        }
        if nodes.len() < 50 {
            break;
        }
    }
    Ok(())
}

fn cookie(web: &Web<'_>, u: &Url, fields: &mut url::form_urlencoded::Serializer<'_, String>) {
    if let Some(header) = web.cookies().header_for(u)
        && let Ok(s) = header.to_str()
        && let Some(t) = s.split(';').find_map(|c| c.trim().strip_prefix("t="))
    {
        fields.append_pair("t", t);
    }
}
fn drop_data(html: &str) -> Result<Value> {
    if let Ok(v) = json(html) {
        return Ok(v);
    }
    if let Some((_, raw)) = html.split_once(".responseReceived(") {
        let encoded = serde_json::Deserializer::from_str(raw)
            .into_iter::<String>()
            .next()
            .ok_or(Error::Protocol)?
            .map_err(|_| Error::Protocol)?;
        return json(&encoded);
    }
    embedded(html, "Edison.registerStreamedPrefetch(")
}
pub(super) fn dropbox(web: &mut Web<'_>, u: &Url, out: &mut List<'_>) -> Result<()> {
    let p = unlock(web, u, out)?;
    let root = &p.url;
    let rl = param(root, "rlkey").or_else(|| param(u, "rlkey"));
    let token = embedded(&p.body, "\"folderShareToken\"").unwrap_or_default();
    let mut v = match drop_data(&p.body) {
        _ if token.is_object()
            && !p.body.contains(".responseReceived(")
            && !p.body.contains("\"entries\"") =>
        {
            drop_page(web, &token, rl.as_deref(), None)?
        }

        Ok(v) => v,
        Err(_) if root.path().starts_with("/s/") || root.path().starts_with("/scl/fi/") => {
            let name = root.path_segments().and_then(Iterator::last).map(unescape);
            out.add(root.clone(), name, None, None);
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    out.title = embedded(&p.body, "\"folderSharedLinkInfo\"")
        .ok()
        .and_then(|info| string(&info["displayName"]))
        .or_else(|| string(&v["folder_name"]))
        .or_else(|| string(&v["name"]));

    while out.page() {
        for item in rows(&v["entries"])? {
            if !out.more() {
                break;
            }
            let mut file =
                parse_http_url(&id(&item["href"])?, Some(root)).ok_or(Error::Protocol)?;
            if site_host(&file) != Some("dropbox.com") {
                continue;
            }
            if let Some(key) = &rl
                && param(&file, "rlkey").is_none()
            {
                file.query_pairs_mut().append_pair("rlkey", key);
            }
            out.add(
                file,
                string(&item["filename"]),
                number(&item["bytes"]),
                out.title.clone(),
            );
        }
        let Some(voucher) = v["next_request_voucher"].as_str().filter(|s| !s.is_empty()) else {
            break;
        };
        if v["has_more_entries"] == false || !out.more() || out.pages >= out.options.max_pages {
            break;
        }
        v = drop_page(web, &token, rl.as_deref(), Some(voucher))?;
    }
    Ok(())
}

fn drop_page(
    web: &mut Web<'_>,
    token: &Value,
    rl: Option<&str>,
    voucher: Option<&str>,
) -> Result<Value> {
    let api = parse("https://www.dropbox.com/list_shared_link_folder_entries")?;
    let mut form = url::form_urlencoded::Serializer::new(String::new());
    form.append_pair("is_xhr", "true");
    if let Some(v) = voucher {
        form.append_pair("voucher", v);
    }
    if let Some(key) = rl {
        form.append_pair("rlkey", key);
    }
    for (key, field) in [
        ("link_key", "linkKey"),
        ("secure_hash", "secureHash"),
        ("sub_path", "subPath"),
        ("link_type", "linkType"),
    ] {
        if let Some(s) = token[field].as_str() {
            form.append_pair(key, s);
        }
    }
    cookie(web, &api, &mut form);
    json(&checked(web.page(Method::Post(form.finish()), &api)?)?.body)
}
