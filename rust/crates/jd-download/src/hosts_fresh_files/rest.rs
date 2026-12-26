use super::{
    Error, HeaderMap, HeaderValue, Item, Link, MAX_CHUNKS, Method, Page, Url, Value, Web, decode,
    first, header, json, pages, rx, size, validate, wait,
};

pub(super) fn json_body(page: &Page) -> Result<Value, Error> {
    validate(page)?;
    serde_json::from_str(&page.body).map_err(|_| Error::Invalid)
}
pub(super) fn string(v: &Value) -> Result<&str, Error> {
    v.as_str().filter(|s| !s.is_empty()).ok_or(Error::Invalid)
}
pub(super) fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}

fn post(web: &mut Web<'_>, link: &Link, path: &str, body: &Value) -> Result<Value, Error> {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(header::ACCEPT, HeaderValue::from_static("application/json"));
    let url = link.url.join(path).map_err(|_| Error::Invalid)?;
    let page = web.page_with_headers(Method::Post(body.to_string()), &url, &headers)?;
    let v = json_body(&page)?;
    if let Some(error) = v["error"].as_object() {
        let delay = error.get("retryAfter").and_then(number).filter(|d| *d > 0);
        return Err(
            match error
                .get("code")
                .and_then(Value::as_str)
                .unwrap_or_default()
            {
                "NOT_FOUND" | "REMOVED" | "UNSUPPORTED" => Error::Missing,
                "PASSWORD_REQUIRED" | "WRONG_PASSWORD" => Error::Password,
                "BLOCKED" | "INVALID_KEY" | "ACCOUNT_SUSPENDED" => Error::Account,
                "TOO_MANY_DOWNLOADS" => Error::RateLimited(delay.unwrap_or(30)),
                "RATE_LIMITED" => Error::RateLimited(delay.unwrap_or(60)),
                "MAINTENANCE" | "UNAVAILABLE" => Error::Unavailable(delay.unwrap_or(300)),
                _ => Error::Invalid,
            },
        );
    }
    Ok(v)
}

pub(super) fn chunkzer(link: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    if !link.url.path().starts_with("/f/") {
        return Err(Error::Missing);
    }
    let result = post(
        web,
        link,
        "/api/v1/downloads/check",
        &json!({"items":[link.fid]}),
    )?;
    let [file] = result["items"].as_array().ok_or(Error::Invalid)?.as_slice() else {
        return Err(Error::Invalid);
    };
    match string(&file["status"])? {
        "online" => {}
        "blocked" if !download => return Item::new(&link.fid, None),
        "blocked" => return Err(Error::Account),
        _ => return Err(Error::Missing),
    }
    let mut item = Item::new(string(&file["name"])?, number(&file["size"]))?;
    if !download {
        return Ok(item);
    }
    if file["passwordProtected"] == true {
        return Err(Error::Password);
    }
    let mut request = json!({"item":link.fid});
    let mut elapsed = 0u64;
    for _ in 0..10 {
        let response = post(web, link, "/api/v1/downloads/link", &request)?;
        if !response["wait"].is_null() {
            let ms = number(&response["wait"]["ms"]).ok_or(Error::Invalid)?;
            elapsed = elapsed.saturating_add(ms);
            if elapsed > 120_000 {
                return Err(Error::Unavailable(ms.div_ceil(1000)));
            }
            request["ticket"] = Value::from(string(&response["wait"]["ticket"])?);
            wait(web, ms)?;
            continue;
        }
        item.direct(string(&response["url"])?)?;
        item.chunks = number(&response["connections"])
            .and_then(|v| v.try_into().ok())
            .unwrap_or(1);
        return Ok(item);
    }
    Err(Error::Unavailable(60))
}

pub(super) fn video(link: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    let fid = &link.fid;
    let (mut title, media) = if link.host == "vidara.to" {
        let data = post(
            web,
            link,
            "/api/stream",
            &json!({"device":"web","filecode":fid}),
        )?;
        let mut title = data["title"].as_str().unwrap_or_default().to_owned();
        if !title.chars().any(char::is_alphanumeric) {
            let page = web.page(Method::Get, &link.url)?;
            validate(&page)?;
            title = first(rx!(r"<title>\s*(?:Watch)?\s*([^<]+)<"), &page.body)
                .map(decode)
                .filter(|s| s.chars().any(char::is_alphanumeric))
                .unwrap_or_else(|| fid.clone());
        }
        (title, download.then(|| data["streaming_url"].clone()))
    } else {
        let page = web.page(Method::Get, &link.url)?;
        validate(&page)?;
        let raw = first(
            rx!(r#"<script[^>]*id=["']video-data["'][^>]*>(.*?)</script>"#),
            &page.body,
        )
        .ok_or(Error::Invalid)?;
        let data: Value = serde_json::from_str(raw).map_err(|_| Error::Invalid)?;
        let video = &data["video"];
        if !video.is_object() {
            return Err(Error::Invalid);
        }
        if video["encodingStatus"] != "completed" {
            return Err(Error::Unavailable(300));
        }
        let title = string(&video["originalName"])
            .or_else(|_| string(&video["title"]))
            .unwrap_or(fid);
        let media = if download {
            let blob = first(
                rx!(r#"<script[^>]*id=["']token-blob["'][^>]*>([^<]+)"#),
                &page.body,
            )
            .ok_or(Error::Invalid)?;
            let response = post(
                web,
                link,
                &format!("/api/videos/{fid}/resolve"),
                &json!({"blob":blob.trim()}),
            )?;
            Some(response["signedVideoUrl"].clone())
        } else {
            None
        };
        (title.to_owned(), media)
    };
    title = title.trim().to_owned();
    if !title.to_ascii_lowercase().ends_with(".mp4") {
        if let Some(base) = first(rx!(r"^(.+)\.(?:mkv|avi|mov|webm|flv|wmv)$"), &title) {
            title = base.to_owned();
        }
        title.push_str(".mp4");
    }
    let mut item = Item::new(&title, None)?;
    if let Some(value) = media {
        item.direct(string(&value)?)?;
    }
    if link.host == "firestream.to" {
        item.chunks = MAX_CHUNKS;
    }
    Ok(item)
}

pub(super) fn data(
    link: &Link,
    web: &mut Web<'_>,
    download: bool,
    token: Option<&str>,
) -> Result<Item, Error> {
    let api = link
        .url
        .join(&format!(
            "/api.php?act=check_download_links&links={}%2C",
            link.url
        ))
        .map_err(|_| Error::Invalid)?;
    let result = json_body(&web.page(Method::Get, &api)?)?;
    if !result["link_info"].is_object() {
        return Err(if result["msg"] == "wrong link" {
            Error::Missing
        } else {
            Error::Invalid
        });
    }
    let file = &result["link_info"][link.url.as_str()];
    if !file["status"]
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case("online"))
    {
        return Err(Error::Missing);
    }
    let mut item = Item::new(
        string(&file["filename"]).unwrap_or(&link.fid),
        file["filesize"].as_str().and_then(|s| size(s, None)),
    )?;
    if !download {
        return Ok(item);
    }
    if file["info"]
        .as_str()
        .is_some_and(|s| rx!("only premium").is_match(s))
    {
        return Err(Error::Premium);
    }
    let page = web.page(Method::Get, &link.url)?;
    pages::errors(&page)?;
    if let Some(mut form) = pages::form(&page, "form#captcha_form")? {
        form.put("g-recaptcha-response", token.ok_or(Error::Captcha)?);
        let page = form.submit(web, true)?;
        let data = json_body(&page)?;
        item.direct(string(&data["redirect"]).map_err(|_| Error::Captcha)?)?;
    } else {
        let raw = first(
            rx!(r#"["'](https://ddl\d+\.data\.hu/get/\d+/\d+/[^"']+)["']"#),
            &page.body,
        )
        .ok_or(Error::Invalid)?;
        item.direct(&decode(raw))?;
    }
    Ok(item)
}

pub(super) fn xhr() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(header::ACCEPT, HeaderValue::from_static("*/*"));
    headers.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    headers
}

pub(super) fn mirrors(link: &Link, web: &mut Web<'_>, item: &mut Item) -> Result<(), Error> {
    let mut headers = xhr();
    headers.insert("x-mod-sbb-ctype", HeaderValue::from_static("xhr"));
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/x-www-form-urlencoded; charset=UTF-8"),
    );
    let mut ajax = |name: &str, body: String| {
        let url = link
            .url
            .join(&format!("/libs/otf/{name}.otf.php"))
            .map_err(|_| Error::Invalid)?;
        let page = web.page_with_headers(Method::Post(body), &url, &headers)?;
        validate(&page)?;
        Ok::<_, Error>(page)
    };
    ajax("checks", "w=waitingtime".to_owned())?;
    let response = ajax(
        "mirrors",
        format!("submit=submit&action=getdownloadmirrors&fid={}", link.fid),
    )?;
    for cap in rx!(r#""url"\s*:\s*("(?:\\.|[^"\\])*")"#)
        .captures_iter(&response.body)
        .take(32)
    {
        let raw: String = serde_json::from_str(&cap[1]).map_err(|_| Error::Invalid)?;
        let url = Url::parse(&raw).map_err(|_| Error::Invalid)?;
        if super::check_media(link.host, &url).is_ok() {
            item.media.push(url);
        }
    }
    if item.media.is_empty() {
        return Err(Error::Unavailable(300));
    }
    item.chunks = MAX_CHUNKS;
    Ok(())
}
