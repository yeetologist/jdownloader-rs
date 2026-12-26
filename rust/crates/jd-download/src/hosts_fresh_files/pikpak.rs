use super::{
    Error, HeaderMap, HeaderValue, Item, Link, MAX_CHUNKS, Method, Url, Value, Web, first, header,
    json, rest, rx,
};
use md5::{Digest, Md5};
use std::time::{SystemTime, UNIX_EPOCH};

const CLIENT: &str = "YUMx5nI8ZU8Ap8pm";

fn uuid() -> Result<String, Error> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| Error::Request)?;
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}

fn config(web: &mut Web<'_>) -> Result<String, Error> {
    let id = uuid()?;
    let url = Url::parse(&format!(
        "https://mypikpak.com/s/{}-{}-{}-{}-{}",
        &id[..8],
        &id[8..12],
        &id[12..16],
        &id[16..20],
        &id[20..]
    ))
    .map_err(|_| Error::Invalid)?;
    let page = web.page(Method::Get, &url)?;
    super::validate(&page)?;
    let base = url.join("/s/pikcloud/").map_err(|_| Error::Invalid)?;
    let mut seen = std::collections::HashSet::new();
    for m in rx!(r"/s/pikcloud/([a-z0-9_.-]+\.js)")
        .captures_iter(&page.body)
        .take(32)
    {
        if !seen.insert(m[1].to_owned()) {
            continue;
        }
        let js = web.page(Method::Get, &base.join(&m[1]).map_err(|_| Error::Invalid)?)?;
        if let Some(name) = first(
            rx!(r"\{xBase:\w+\}\s*=\s*await import\(`\./([a-z0-9_.-]+\.js)`\)"),
            &js.body,
        ) {
            let script = web.page(Method::Get, &base.join(name).map_err(|_| Error::Invalid)?)?;
            super::validate(&script)?;
            return Ok(script.body);
        }
    }
    Err(Error::Invalid)
}

fn token(web: &mut Web<'_>, device: &str, headers: &HeaderMap) -> Result<HeaderValue, Error> {
    let js = config(web)?;
    let algorithms = first(rx!(r"algorithms:\[(.*?)\]"), &js).ok_or(Error::Invalid)?;
    let version = first(rx!("clientVersion:`([^`]+)`"), &js).ok_or(Error::Invalid)?;
    let package = first(rx!("packageName:`([^`]+)`"), &js).ok_or(Error::Invalid)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error::Request)?
        .as_millis()
        .to_string();
    let mut sign = format!("{CLIENT}{version}{package}{device}{now}");
    let mut count = 0;
    for m in rx!("alg:`([^`]+)`").captures_iter(algorithms) {
        if &m[1] != "md5" || count >= 64 {
            return Err(Error::Unsupported);
        }
        count += 1;
    }
    let salts: Vec<_> = rx!("salt:`([^`]*)`")
        .captures_iter(algorithms)
        .take(65)
        .collect();
    if count == 0 || count != salts.len() {
        return Err(Error::Invalid);
    }
    for salt in salts {
        let digest = Md5::new()
            .chain_update(sign)
            .chain_update(&salt[1])
            .finalize();
        sign = format!("{:032x}", u128::from_be_bytes(digest.into()));
    }
    let body = json!({"client_id":CLIENT,"action":"POST:/config/v1/basic","device_id":device,
"meta":{"captcha_sign":format!("1.{sign}"),"client_version":version,"package_name":package,"user_id":"","timestamp":now}});
    let mut init = headers.clone();
    for (name, value) in [
        ("x-client-version", "1.0.0"),
        ("x-device-model", "chrome%2F157.0.0.0"),
        ("x-device-name", "PC-Chrome"),
        ("x-net-work-type", "NONE"),
        ("x-os-version", "Win32"),
        ("x-platform-version", "1"),
        ("x-protocol-version", "301"),
        ("x-provider-name", "NONE"),
        ("x-sdk-version", "8.1.4"),
    ] {
        init.insert(name, HeaderValue::from_static(value));
    }
    init.insert(
        "x-device-sign",
        HeaderValue::from_str(&format!("wdi10.{device}{}", "x".repeat(32)))
            .map_err(|_| Error::Invalid)?,
    );
    let url = Url::parse("https://user.mypikpak.com/v1/shield/captcha/init")
        .map_err(|_| Error::Invalid)?;
    let page = web.page_with_headers(Method::Post(body.to_string()), &url, &init)?;
    let data = rest::json_body(&page)?;
    HeaderValue::from_str(rest::string(&data["captcha_token"]).map_err(|_| Error::Captcha)?)
        .map_err(|_| Error::Invalid)
}

fn drive(
    web: &mut Web<'_>,
    headers: &mut HeaderMap,
    device: &str,
    url: &Url,
) -> Result<Value, Error> {
    for attempt in 0..2 {
        if attempt == 1 || !headers.contains_key("x-captcha-token") {
            headers.remove("x-captcha-token");
            headers.insert("x-captcha-token", token(web, device, headers)?);
        }
        let page = web.page_with_headers(Method::Get, url, headers)?;
        if matches!(page.status, 400 | 401 | 403 | 200) {
            let data: Value = serde_json::from_str(&page.body).map_err(|_| Error::Invalid)?;
            match data["error"].as_str() {
                Some("captcha_invalid") => continue,
                Some(_) => return Err(Error::Missing),
                None => {}
            }
            match data["share_status"].as_str() {
                Some("PASS_CODE_EMPTY" | "PASS_CODE_ERROR") => return Err(Error::Password),
                None | Some("OK") => {
                    super::validate(&page)?;
                    return Ok(data);
                }
                _ => return Err(Error::Missing),
            }
        }
        super::validate(&page)?;
    }
    Err(Error::Captcha)
}

pub(super) fn read(link: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    let (share, file) = link.fid.split_once('/').ok_or(Error::Invalid)?;
    let device = uuid()?;
    let mut headers = HeaderMap::new();
    headers.insert("x-client-id", HeaderValue::from_static(CLIENT));
    headers.insert(
        "x-device-id",
        HeaderValue::from_str(&device).map_err(|_| Error::Invalid)?,
    );
    headers.insert("x-user-id", HeaderValue::from_static(""));
    headers.insert("x-global-file-token", HeaderValue::from_static(""));
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(
        header::ORIGIN,
        HeaderValue::from_static("https://mypikpak.com"),
    );
    headers.insert(
        header::REFERER,
        HeaderValue::from_static("https://mypikpak.com/"),
    );
    let mut url =
        Url::parse("https://api-drive.mypikpak.com/drive/v1/share").map_err(|_| Error::Invalid)?;
    url.query_pairs_mut()
        .append_pair("limit", "1")
        .append_pair("share_id", share);
    let status = drive(web, &mut headers, &device, &url)?;
    url.set_path("/drive/v1/share/file_info");
    url.query_pairs_mut()
        .clear()
        .append_pair("share_id", share)
        .append_pair("file_id", file);
    if let Ok(pass) = rest::string(&status["pass_code_token"]) {
        url.query_pairs_mut().append_pair("pass_code_token", pass);
    }
    let data = drive(web, &mut headers, &device, &url)?;
    let file = &data["file_info"];
    let mut item = Item::new(rest::string(&file["name"])?, rest::number(&file["size"]))?;
    if download {
        let raw = rest::string(&file["web_content_link"]).or_else(|_| {
            let media = file["medias"]
                .as_array()
                .and_then(|list| list.iter().find(|m| m["is_origin"] == true))
                .ok_or(Error::Invalid)?;
            rest::string(&media["link"]["url"])
        })?;
        item.direct(raw)?;
        item.chunks = MAX_CHUNKS;
    }
    Ok(item)
}
