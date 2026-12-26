use super::{
    Error, HeaderMap, HeaderValue, Item, LOOPBACK_VAR, Link, Method, Url, Value, Web, header, json,
    validate,
};
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

pub(super) fn string(v: &Value) -> Result<&str, Error> {
    v.as_str().filter(|s| !s.is_empty()).ok_or(Error::Invalid)
}
pub(super) fn parse(body: &str) -> Result<Value, Error> {
    let data: Value = serde_json::from_str(body).map_err(|_| Error::Invalid)?;
    if data["expired"] == true || data["isExpired"] == true {
        return Err(Error::Missing);
    }
    if data["password_required"] == true || data["passwordRequired"] == true {
        return Err(Error::Private);
    }
    Ok(data)
}
fn request(
    web: &mut Web<'_>,
    url: &str,
    method: Method,
    headers: &HeaderMap,
) -> Result<Value, Error> {
    let url = Url::parse(url).map_err(|_| Error::Invalid)?;
    let page = web.page_with_headers(method, &url, headers)?;
    if page.status == 500 && url.host_str() == Some("www.filemail.com") {
        return Err(Error::Missing);
    }
    validate(&page)?;
    parse(&page.body)
}
fn get(web: &mut Web<'_>, url: &str) -> Result<Value, Error> {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::ACCEPT,
        HeaderValue::from_static("application/json, text/plain, */*"),
    );
    request(web, url, Method::Get, &headers)
}
pub(super) fn mail(link: &Link, web: &mut Web<'_>) -> Result<Item, Error> {
    let mut id = link.fid.clone();
    if link
        .url
        .host_str()
        .is_some_and(|h| h.ends_with("fil.email"))
    {
        web.check()?;
        let response = web
            .api
            .get(&link.url, &HeaderMap::new(), None)
            .map_err(|_| Error::Request)?;
        if let Some(wait) = crate::retry::response_delay(&response) {
            return Err(Error::Unavailable(wait));
        }
        if response.status().as_u16() == 429 {
            return Err(Error::Unavailable(300));
        }
        if response.status().as_u16() == 401 {
            return Err(Error::Private);
        }
        let target = super::hostweb::redirect(response.status(), response.headers(), &link.url)
            .ok_or(Error::Missing)??;
        super::check_media("filemail.com", &target)?;
        if !matches!(target.host_str(), Some("filemail.com" | "www.filemail.com")) {
            return Err(Error::Invalid);
        }
        super::first(super::rx!(r"^/d/([a-z0-9]+)$"), target.path())
            .ok_or(Error::Missing)?
            .clone_into(&mut id);
    }
    let data = get(
        web,
        &format!(
            "https://www.filemail.com/api/transfer/get?filesLimit=100&skipreg=false&transferid={id}"
        ),
    )?;
    let t = &data["transfer"];
    if t["isexpired"] == true {
        return Err(Error::Missing);
    }
    if t["passwordprotected"] == true {
        return Err(Error::Private);
    }
    let mut item = if let [file] = t["files"].as_array().ok_or(Error::Invalid)?.as_slice() {
        let mut item = Item::new(string(&file["filename"])?, file["filesize"].as_u64());
        item.direct(string(&file["downloadurl"])?)?;
        item
    } else {
        let title = string(&t["message"]).map_or_else(|_| id.clone(), |s| format!("{id}_{s}"));
        let mut item = Item::new(&format!("{title}.zip"), t["size"].as_u64());
        item.direct(string(&t["compressedfileurl"])?)?;
        item
    };
    item.id = Some(id);
    Ok(item)
}

pub(super) fn send(link: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    web.seed_domain("sendgb.com", "l_code_3", "en");
    let base = format!("https://api.sendgb.com/api/download/{}", link.fid);
    let data = get(web, &base)?;
    if data["ok"] != true {
        return Err(Error::Missing);
    }
    let files = data["files"].as_array().ok_or(Error::Missing)?;
    let [f] = files.as_slice() else {
        return Err(if files.is_empty() {
            Error::Missing
        } else {
            Error::Unsupported
        });
    };
    if f.get("is_unlocked").unwrap_or_else(|| &data["is_unlocked"]) != true {
        return Err(Error::Private);
    }
    let mut item = Item::new(string(&f["name"])?, f["size"].as_u64());
    if download {
        let mut url = Url::parse(&format!("{base}/presign")).map_err(|_| Error::Invalid)?;
        url.query_pairs_mut().append_pair("key", string(&f["key"])?);
        let signed = get(web, url.as_str())?;
        if signed["ok"] != true {
            return Err(Error::Invalid);
        }
        item.direct(string(&signed["url"])?)?;
    }
    Ok(item)
}

pub(super) fn now(link: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    let base = "https://www.transfernow.net/api/transfer/downloads";
    let query = format!(
        "transferId={}&userSecret={}&preview=false",
        link.fid, link.extra
    );
    let data = get(web, &format!("{base}/metadata?{query}"))?;
    if !string(&data["status"])?.eq_ignore_ascii_case("enabled") {
        return Err(Error::Missing);
    }
    if data["needPassword"] == true && download {
        return Err(Error::Private);
    }
    let files = data["files"].as_array().ok_or(Error::Invalid)?;
    let total = files
        .iter()
        .try_fold(0u64, |n, f| n.checked_add(f["size"].as_u64()?))
        .ok_or(Error::Invalid)?;
    let (mut item, id) = match files.as_slice() {
        [] => return Err(Error::Missing),
        [f] => (
            Item::new(string(&f["name"])?, Some(total)),
            string(&f["id"])?,
        ),
        _ => (
            Item::new(
                &format!("{}.zip", string(&data["transferName"]).unwrap_or(&link.fid)),
                Some(total),
            ),
            "",
        ),
    };
    if download {
        let mut url = Url::parse(&format!("{base}/link?{query}")).map_err(|_| Error::Invalid)?;
        url.query_pairs_mut().append_pair("fileId", id);
        item.direct(string(&get(web, url.as_str())?["url"])?)?;
    }
    Ok(item)
}

pub(super) type Put = fn(Url, HeaderMap, Value) -> Result<Value, Error>;
pub(super) fn put(mut url: Url, headers: HeaderMap, body: Value) -> Result<Value, Error> {
    if url.host_str() != Some("transfer.eu-central-1.fromsmash.co") || url.scheme() != "https" {
        return Err(Error::Invalid);
    }
    if let Ok(port) = std::env::var(LOOPBACK_VAR) {
        let port = port.parse::<u16>().map_err(|_| Error::Invalid)?;
        url = Url::parse(&format!(
            "http://127.0.0.1:{port}{}",
            &url[url::Position::BeforePath..]
        ))
        .map_err(|_| Error::Invalid)?;
    }
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| Error::Request)?;
        rt.block_on(async move {
            let client = reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(30))
                .build()
                .map_err(|_| Error::Request)?;
            let mut response = client
                .put(url)
                .headers(headers)
                .body(body.to_string())
                .send()
                .await
                .map_err(|_| Error::Request)?;
            match response.status().as_u16() {
                200..=299 => {}
                401 | 403 => return Err(Error::Private),
                404 | 410 => return Err(Error::Missing),
                429 | 503 => return Err(Error::Unavailable(300)),
                _ => return Err(Error::Request),
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|_| Error::Request)? {
                if bytes.len() + chunk.len() > 4 << 20 {
                    return Err(Error::Invalid);
                }
                bytes.extend_from_slice(&chunk);
            }
            parse(std::str::from_utf8(&bytes).map_err(|_| Error::Invalid)?)
        })
    })
    .join()
    .map_err(|_| Error::Request)?
}

pub(super) fn smash(link: &Link, web: &mut Web<'_>, send_put: Put) -> Result<Item, Error> {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::ACCEPT,
        HeaderValue::from_static("application/json, text/plain, */*"),
    );
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    for key in [header::ORIGIN, header::REFERER] {
        headers.insert(key, HeaderValue::from_static("https://fromsmash.com"));
    }
    let account = request(
        web,
        "https://iam.eu-central-1.fromsmash.co/account",
        Method::Post("{}".to_owned()),
        &headers,
    )?;
    let token = string(&account["account"]["token"]["token"])?;
    for key in [header::ORIGIN, header::REFERER] {
        headers.insert(
            key,
            HeaderValue::from_str(&link.url.origin().ascii_serialization())
                .map_err(|_| Error::Invalid)?,
        );
    }
    headers.insert(
        header::AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| Error::Invalid)?,
    );
    let url = Url::parse(&format!(
        "https://transfer.eu-central-1.fromsmash.co/transfer/{}/urls?version=07-2020",
        link.fid
    ))
    .map_err(|_| Error::Invalid)?;
    web.check()?;
    let data = send_put(url, headers, json!({"files":[{"id":link.extra}]}))?;
    web.check()?;
    let f = &data["transfer"]["files"][0];
    let name = f["name"]
        .as_str()
        .or_else(|| f["path"].as_str()?.rsplit('/').next())
        .unwrap_or(&link.extra);
    let mut item = Item::new(name, f["size"].as_u64());
    item.direct(string(&f["url"])?)?;
    Ok(item)
}

fn mega(web: &mut Web<'_>, id: Option<&str>, cmd: &Value) -> Result<Value, Error> {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let mut url = format!(
        "https://bt7.api.mega.co.nz/cs?id={}&v=3&domain=transferit",
        SEQ.fetch_add(1, Ordering::Relaxed)
    );
    if let Some(id) = id {
        url.push_str("&x=");
        url.push_str(id);
    }
    let data = request(
        web,
        &url,
        Method::Post(json!([cmd]).to_string()),
        &HeaderMap::new(),
    )?;
    let entry = data.get(0).unwrap_or(&data);
    match entry.as_i64().or_else(|| entry["e"].as_i64()) {
        Some(-8 | -9 | -16) => Err(Error::Missing),
        Some(-14) => Err(Error::Private),
        Some(-17) => Err(Error::Unavailable(3600)),
        Some(-3 | -4 | -6 | -11 | -18) => Err(Error::Unavailable(300)),
        Some(..=-1) => Err(Error::Invalid),
        _ => Ok(entry.clone()),
    }
}
pub(super) fn transfer(link: &Link, web: &mut Web<'_>) -> Result<Item, Error> {
    let id = &link.fid;
    let info = mega(web, None, &json!({"a":"xi","xh":id}))?;
    let pw = &info["pw"];
    if !pw.is_null() && pw != false && pw != 0 && pw != "0" && pw != "" {
        return Err(Error::Private);
    }
    let list = mega(web, Some(id), &json!({"a":"f","c":1,"r":1}))?;
    let mut files = list["f"]
        .as_array()
        .ok_or(Error::Invalid)?
        .iter()
        .filter(|n| n["t"] == 0);
    let node = files.next().ok_or(Error::Missing)?;
    if files.next().is_some() {
        return Err(Error::Unsupported);
    }
    let handle = string(&node["h"])?;
    let file = mega(
        web,
        Some(id),
        &json!({"a":"g","n":handle,"pt":1,"g":1,"ssl":1}),
    )?;
    let mut item = Item::new(handle, file["s"].as_u64().or_else(|| node["s"].as_u64()));
    item.id = Some(format!("transferit://transfer/{id}/node/{handle}"));
    item.direct(string(&file["g"])?)?;
    Ok(item)
}
