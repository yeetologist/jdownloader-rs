use super::{
    Error, HeaderMap, HeaderValue, Item, Link, Method, Url, Value, Web, checked, delay, field, get,
    header, join, json, rx,
};
use base64::{Engine, engine::general_purpose::URL_SAFE};
use md5::{Digest, Md5};

fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}
pub(super) fn read(
    l: &Link,
    w: &mut Web<'_>,
    download: bool,
    token: Option<&str>,
) -> Result<Item, Error> {
    let id = &l.fid;
    let path = match l.site {
        "music.163.com" => return music(l, w, download),
        "flyfile.app" => format!("https://api.flyfile.app/api/public/file/{id}"),
        "upclouds.to" => format!("/backend/public/api/v1/s/{id}"),
        "linkbox.to" => format!(
            "/api/file/detail?platform=web&pf=web&lan=en&itemId={id}&needUser=1&needTpInfo=1&token="
        ),
        "bbupload.to" => format!("/ajax.php?action=getdownload&data={id}"),
        _ => return Err(Error::InvalidUrl),
    };
    let url = join(&l.url, &path)?;
    let v = json(&get(w, &url)?)?;
    let data = &v["data"];
    match l.site {
        "flyfile.app" => fly(w, &url, &v, download, token),
        "upclouds.to" => {
            if !v["error"].is_null() {
                return Err(Error::NotFound);
            }
            let mut item = Item::new(
                field(&data["original_name"])?,
                number(&data["size_bytes"]),
                None,
            );
            if download {
                let d = json(&get(w, &join(&url, &format!("{path}/download"))?)?)?;
                if !d["error"].is_null() {
                    return Err(Error::Restricted);
                }
                item.media.push(field(&d["data"]["download_url"])?.into());
            }
            Ok(item)
        }
        "linkbox.to" => {
            match number(&v["status"]) {
                Some(1403) => return Err(Error::NotFound),
                Some(50001 | 50002) => return Err(Error::AccountRequired),
                Some(1) if data.is_null() => return Err(Error::NotFound),
                Some(1) => (),
                _ => return Err(Error::Protocol),
            }
            let f = &data["itemInfo"];
            let mut name = field(&f["name"])?.trim().to_owned();
            if let Ok(ext) = field(&f["sub_type"]) {
                let suffix = format!(".{}", ext.trim_start_matches('.'));
                if !name.to_lowercase().ends_with(&suffix.to_lowercase()) {
                    name.push_str(&suffix);
                }
            }
            let item = Item::new(name, number(&f["size"]), f["url"].as_str());
            if download && item.media.is_empty() {
                return Err(Error::AccountRequired);
            }
            Ok(item)
        }
        _ => Ok(Item::new(
            data["FileName"].as_str().ok_or(Error::NotFound)?,
            number(&data["filesize"]),
            data["downloadUrl"].as_str(),
        )),
    }
}

fn fly(
    w: &mut Web<'_>,
    url: &Url,
    v: &Value,
    download: bool,
    token: Option<&str>,
) -> Result<Item, Error> {
    let stream = &v["videoSettings"];
    let disabled = stream["disableDownload"] == true;
    let bytes = if disabled {
        stream["videoAsset"]["qualities"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|q| {
                q["status"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("ready"))
            })
            .filter_map(|q| number(&q["sizeBytes"]))
            .max()
    } else {
        number(&v["size"])
    };
    let mut item = Item::new(field(&v["name"])?, bytes, None);
    if !download {
        return Ok(item);
    }
    if !field(&v["status"])?.eq_ignore_ascii_case("ready") {
        return Err(Error::Restricted);
    }
    if disabled {
        return Err(Error::Unsupported);
    }
    let captcha = token.ok_or(Error::CaptchaRequired)?;
    let id = field(&v["token"])?;
    if !rx!(r"^[a-z0-9_-]+$").is_match(id) {
        return Err(Error::Protocol);
    }
    let mut headers = HeaderMap::new();
    headers.insert(
        header::ORIGIN,
        HeaderValue::from_static("https://flyfile.app"),
    );
    headers.insert(
        header::REFERER,
        HeaderValue::from_str(&format!("https://flyfile.app/download/{id}"))
            .map_err(|_| Error::Protocol)?,
    );
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    let mut post = |path: &str, body: String| {
        json(&checked(w.page_with_headers(
            Method::Post(body),
            &join(url, path)?,
            &headers,
        )?)?)
    };
    let nonce = post("/api/download/nonce", String::new())?;
    field(&nonce["nonce"])?;
    let body = serde_json::json!({"hasAdblock":false,"nonce":"","quality":"original","turnstileToken":captcha});
    let result = post(&format!("/api/download/assign/{id}"), body.to_string())?;
    item.media.push(format!(
        "{}/download/{}",
        field(&result["url"])?.trim_end_matches('/'),
        field(&result["token"])?
    ));
    Ok(item)
}

fn music(l: &Link, w: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    if l.url.scheme() == "decrypted" {
        return Err(Error::Unsupported);
    }
    let id = &l.fid;
    w.seed_domain(l.site, "appver", "2.0.2");
    w.set_last_url(Some(join(&l.url, "/")?));
    if l.url.path() == "/mv" {
        let v = json(&get(
            w,
            &join(&l.url, &format!("/api/mv/detail?id={id}&type=mp4"))?,
        )?)?;
        let m = &v["data"];
        if m.is_null() {
            return Err(Error::NotFound);
        }
        let direct = ["1080", "720", "360", "240"]
            .iter()
            .find_map(|q| m["brs"][q].as_str());
        let date = m["publishTime"].as_str().unwrap_or("-");
        let artist = field(&m["artistName"])?;
        let title = field(&m["name"])?;
        return Ok(Item::new(
            format!("-.{date}_{artist} - - - {title}.mp4"),
            None,
            direct,
        ));
    }
    let path = format!("/api/song/detail/?id={id}&ids=%5B{id}%5D");
    let v = json(&get(w, &join(&l.url, &path)?)?)?;
    let s = &v["songs"][0];
    if s.is_null() {
        return Err(Error::NotFound);
    }
    let artist = field(&s["artists"][0]["name"])?;
    let album = field(&s["album"]["name"])?;
    let title = field(&s["name"])?;
    let date = s["album"]["publishTime"]
        .as_i64()
        .filter(|t| *t > 0)
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map_or_else(|| "-".into(), |dt| dt.format("%Y-%m-%d").to_string());
    let qualities = ["hMusic", "mMusic", "lMusic", "bMusic"].map(|k| &s[k]);
    let top = qualities
        .iter()
        .find(|q| !q.is_null())
        .ok_or(Error::Restricted)?;
    let ext = field(&top["extension"])?;
    let mut item = Item::new(
        format!("-.{date}_{artist} - {album} - {title}.{ext}"),
        number(&top["size"]),
        None,
    );
    for dfs in qualities.iter().filter_map(|q| number(&q["dfsId"])) {
        let masked: Vec<_> = dfs
            .to_string()
            .bytes()
            .zip(b"3go8&$8*3*3h0k(2)2".iter().cycle())
            .map(|(a, b)| a ^ b)
            .collect();
        let key = URL_SAFE.encode(Md5::digest(masked));
        item.media
            .push(format!("https://m9.music.126.net/{key}/{dfs}.mp3"));
    }
    if let Ok(url) = field(&s["mp3Url"]) {
        item.media.push(url.into());
    }
    if download && item.media.is_empty() {
        return Err(delay(1800));
    }
    Ok(item)
}
