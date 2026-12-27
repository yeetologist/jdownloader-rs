use super::{
    CookieJar, Error, HeaderMap, HeaderValue, Item, Link, Method, Url, Web, checked, delay, field,
    first, get, header, join, json, number, rx, status, validate, web,
};

fn token(headers: &HeaderMap, key: &str) -> Result<String, Error> {
    headers
        .get(key)
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty() && !s.contains(';'))
        .map(str::to_owned)
        .ok_or(Error::Protocol)
}
pub(super) fn stack(link: &Link, web: &mut Web<'_>, item: &mut Item) -> Result<(), Error> {
    let folder = link
        .url
        .path()
        .strip_prefix("/s/")
        .ok_or(Error::Unsupported)?;
    let api = join(&link.url, &format!("/api/v2/share/{folder}"))?;
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    let r = web
        .api
        .post(&api, &headers, r#"{"password":""}"#.to_owned(), None)
        .map_err(|_| Error::Network)?;
    if let Some(s) = crate::retry::response_delay(&r) {
        return Err(delay(s));
    }
    match r.status().as_u16() {
        401 => return Err(Error::Restricted),
        503 => return Err(Error::NotFound),
        code => status(code)?,
    }
    let session = token(r.headers(), "x-sharetoken")?;
    let csrf = token(r.headers(), "x-csrf-token")?;
    drop(r);
    web.seed_domain(
        api.host_str().ok_or(Error::InvalidUrl)?,
        "ShareSession",
        &session,
    );
    headers.clear();
    headers.insert(
        "x-sharetoken",
        HeaderValue::from_str(&session).map_err(|_| Error::Protocol)?,
    );
    let root = web::special_json(web, &api, &headers)?;
    let node = if root["dir"] == true {
        if link.url.query().is_none() {
            return Err(Error::Unsupported);
        }
        let parent = number(&root["id"]).ok_or(Error::Protocol)?;
        let nodes = join(
            &api,
            &format!(
                "{folder}/nodes?limit=100&orderBy=default&reverse=false&namePrefixExclude=&parentID={parent}&search=&mediaType=all&offset=0"
            ),
        )?;
        let list = web::special_json(web, &nodes, &headers)?;
        list["nodes"]
            .as_array()
            .ok_or(Error::Protocol)?
            .iter()
            .find(|n| number(&n["id"]) == link.key.parse().ok() && n["dir"] != true)
            .cloned()
            .ok_or(Error::NotFound)?
    } else {
        root
    };
    let id = number(&node["id"]).ok_or(Error::Protocol)?;
    if link.url.query().is_some() && id.to_string() != link.key {
        return Err(Error::NotFound);
    }
    let name = field(&node, "name")?;
    item.info.id = format!("stackstorage://file/{id}");
    name.clone_into(&mut item.info.name);
    item.info.size = number(&node["size"]);
    let mut url = api;
    url.path_segments_mut()
        .map_err(|()| Error::InvalidUrl)?
        .extend(["files", &id.to_string(), "download", name]);
    url.query_pairs_mut()
        .append_pair("contentDisposition", "1")
        .append_pair("CSRF-Token", &csrf);
    item.media = Some(url);
    Ok(())
}

pub(super) fn drive(
    link: &Link,
    web: &mut Web<'_>,
    item: &mut Item,
    download: bool,
) -> Result<CookieJar, Error> {
    let p = get(web, &link.url)?;
    web::restrictions(&p.body)?;
    let pre = json(
        first(rx!(r"var\s+share_Response\s*=\s*(\{.*?\});"), &p.body).ok_or(Error::Protocol)?,
    )?;
    let share = field(&pre, "shareid")?;
    let body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("shareid", share)
        .finish();
    let props = join(&p.url, "/idrive/home/shareProperties")?;
    let v = json(&validate(web.page(Method::Post(body), &props)?)?.body)?;
    let entries = v["contents"].as_array().ok_or(Error::Protocol)?;
    let path = link
        .url
        .path()
        .splitn(6, '/')
        .nth(5)
        .map(|s| percent_encoding::percent_decode_str(s).decode_utf8_lossy());
    let entry = match (path, entries.as_slice()) {
        (Some(path), _) => entries
            .iter()
            .find(|n| {
                n["resourcePath"]
                    .as_str()
                    .is_some_and(|s| s.trim_start_matches('/') == path)
            })
            .ok_or(Error::NotFound)?,
        (None, [one]) => one,
        (None, []) => return Err(Error::NotFound),
        _ => return Err(Error::Unsupported),
    };
    if entry["resourceType"] == "0" || entry["resourceType"] == 0 {
        return Err(Error::Unsupported);
    }
    let path = field(entry, "resourcePath")?;
    field(entry, "name")?.clone_into(&mut item.info.name);
    item.info.size = number(&entry["size"]);
    item.info.id = format!("idrive.com://shareid/{share}/path/{path}");
    let mut cookies = web.cookies();
    if !download {
        return Ok(cookies);
    }
    let host = field(&v, "serverAddress")?;
    let mut url = Url::parse(&format!("https://{host}/evs/downloadFile?version=0"))
        .map_err(|_| Error::InvalidUrl)?;
    if url.host_str() != Some(host) {
        return Err(Error::InvalidUrl);
    }
    checked(link.site, &url)?;
    if let Some(raw) = first(rx!(r#"var\s+evsTokenUrl\s*=\s*["']([^"']+)"#), &p.body) {
        let token = join(&p.url, raw)?;
        checked(link.site, &token)?;
        let reply = web::special(
            web,
            link.site,
            &token,
            http::Method::HEAD,
            HeaderMap::new(),
            String::new(),
        )?;
        cookies.absorb(&token, reply.headers());
        status(reply.status().as_u16())?;
    } else if !cookies
        .header_for(&url)
        .and_then(|h| h.to_str().ok().map(|s| s.contains("EVSID=")))
        .unwrap_or(false)
    {
        return Err(Error::Protocol);
    }
    url.query_pairs_mut().append_pair("p", path);
    item.media = Some(url);
    Ok(cookies)
}
