use super::{
    Error, HeaderMap, HeaderValue, Item, Link, Method, Web, decode, field, first, get, header,
    join, json, json_page, number, post_json, rx, size, validate, wait, xhr,
};

pub(super) fn cat(link: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    let base = join(&link.url, "https://api.filecat.net/")?;
    let meta = json_page(web.page(Method::Get, &join(&base, &format!("file/{}", link.id))?)?)?;
    let mut it = Item::new(
        meta["name"].as_str().unwrap_or(&link.id),
        number(&meta["size"]),
    );
    it.chunks = super::MAX_CHUNKS;
    if !download {
        return Ok(it);
    }
    if meta["premonly"] == true {
        return Err(Error::Account);
    }
    let mut h = HeaderMap::new();
    h.insert(
        "x-url",
        HeaderValue::from_str(link.url.as_str()).map_err(|_| Error::Invalid)?,
    );
    h.insert(
        header::ACCEPT,
        HeaderValue::from_static("application/json, text/plain, */*"),
    );
    validate(web.page_with_headers(Method::Get, &join(&base, "app")?, &h)?)?;
    let v = post_json(
        web,
        &join(&base, "dwnldreq")?,
        &json!({"id":null,"file_uid":link.id,"captcha_token":null}),
        h,
    )?;
    match v["reject_reason"].as_str() {
        Some("ip_daily_downloads_limit" | "daily_downloads_traffic_limit") => {
            return Err(Error::RateLimited(900));
        }
        Some(_) => return Err(Error::Unavailable(900)),
        None => (),
    }
    if v["captcha_needed"] == true {
        return Err(Error::Captcha);
    }
    wait(web, number(&v["wait_sec"]).ok_or(Error::Invalid)?)?;
    let raw = field(&v, "link")?;
    if raw.starts_with('/') || raw.contains("://") {
        it.direct(&base, raw)?;
    } else {
        it.direct(&base, &format!("https://{raw}"))?;
    }
    Ok(it)
}

pub(super) fn datoid(link: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    let mut api = join(&link.url, "https://api.datoid.cz/v1/get-file-details")?;
    api.query_pairs_mut()
        .append_pair("url", &format!("http://datoid.cz{}", link.url.path()));
    let v = json_page(web.page(Method::Get, &api)?)?;
    if let Some(e) = v["error"].as_str() {
        return Err(match e.to_ascii_lowercase().as_str() {
            "file not found" | "file was blocked" | "file was deleted" => Error::Missing,
            "file is password protected" => Error::Password,
            _ => Error::Unavailable(180),
        });
    }
    let f = &v["files"][0];
    let mut it = Item::new(field(f, "filename")?, number(&f["filesize_bytes"]));
    if !download {
        return Ok(it);
    }
    let p = get(web, &link.url)?;
    if !p.url.path().contains(&link.id) {
        return Err(Error::Missing);
    }
    if p.body.contains("file-on-page big-file") {
        return Err(Error::Account);
    }
    if p.body.contains("Soubor byl zablokován") {
        return Err(Error::Unavailable(1800));
    }
    let path = first(
        rx!(r#"detail-download["'][^>]*href=["'](/f/[^"']+)"#),
        &p.body,
    )
    .ok_or(Error::Invalid)?;
    let mut next = join(&p.url, path)?;
    get(web, &next)?;
    let mut headers = xhr();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    let stamp = chrono::Utc::now().timestamp_millis().to_string();
    next.query_pairs_mut()
        .append_pair("request", "1")
        .append_pair("_", &stamp);
    let mut data = json_page(web.page_with_headers(Method::Get, &next, &headers)?)?;
    if field(&data, "download_link").is_err() {
        let mut popup = join(&p.url, "/detail/popup-download")?;
        popup
            .query_pairs_mut()
            .append_pair("code", &link.id)
            .append_pair("_", &stamp);
        let page = validate(web.page_with_headers(Method::Get, &popup, &headers)?)?;
        if rx!(r"IP in use|No anonymous free slots|free-slots-in-use").is_match(&page.body) {
            return Err(Error::RateLimited(300));
        }
        if page.body.contains("hidden big-file") {
            return Err(Error::Account);
        }
        data = serde_json::from_str(&page.body).map_err(|_| Error::Invalid)?;
    }
    it.direct(&p.url, field(&data, "download_link")?)?;
    Ok(it)
}

pub(super) fn anon(link: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    if !link.id.bytes().any(|b| b.is_ascii_uppercase()) {
        return Err(Error::Missing);
    }
    if !download {
        let base = if link.host == "anonfilesnew.com" {
            "https://api.anonfilesnew.com/v3"
        } else {
            "https://filefa.st/api/v1"
        };
        let url = join(&link.url, &format!("{base}/file/{}/info", link.id))?;
        let v = json_page(web.page(Method::Get, &url)?)?;
        if v["status"] == false {
            return Err(Error::Missing);
        }
        let m = &v["data"]["file"]["metadata"];
        return Ok(Item::new(field(m, "name")?, number(&m["size"]["bytes"])));
    }
    let p = get(web, &link.url)?;
    let b = p.body.replace("\\\"", "\"").replace("\\/", "/");
    if rx!(r"File Not Found|Sorry, File does not exist|Requested file might be deleted")
        .is_match(&b)
    {
        return Err(Error::Missing);
    }
    let name = first(rx!(r#"download\s*=\s*["']([^"']+)"#), &b)
        .or_else(|| first(rx!(r#""fileName"\s*:\s*"([^"]+)""#), &b))
        .ok_or(Error::Invalid)?;
    let bytes = first(rx!(r#""bytes"\s*:\s*"?([0-9]+)"#), &b)
        .and_then(|n| n.parse().ok())
        .or_else(|| {
            first(
                rx!(r#"(?:Download\s*\(|"readable"\s*:\s*")([0-9., ]+[KMG]?B)"#),
                &b,
            )
            .and_then(|v| size(v, Some(true)))
        });
    let mut it = Item::new(&decode(name), bytes);
    let raw = first(rx!(r#"["'](https://[^"']+)["']\s*download\s*="#), &b)
        .or_else(|| first(rx!(r#"["'](/f/[a-f0-9-]+)["']"#), &b))
        .or_else(|| first(rx!(r#""fileUrl"\s*:\s*"([^"]+)""#), &b))
        .ok_or(Error::Invalid)?;
    it.direct(&p.url, raw)?;
    Ok(it)
}
