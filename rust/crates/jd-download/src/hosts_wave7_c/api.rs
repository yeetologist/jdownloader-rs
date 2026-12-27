use super::{
    Duration, Error, HeaderMap, HeaderValue, Item, Link, Method, Page, Url, Value, Web, checked,
    decode, field, first, get, header, hostweb, join, json, on_domain, rx,
};
use chrono::{DateTime, Local, NaiveDate};
use serde_json::json;

pub(super) fn ajax(web: &mut Web<'_>, url: &Url, method: Method) -> Result<Page, Error> {
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    headers.insert(
        header::ACCEPT,
        HeaderValue::from_static("application/json, text/javascript, */*; q=0.01"),
    );
    let page = web.page_with_headers(method, url, &headers)?;
    if url.path() == "/api/sharelink/info" {
        match page.status {
            403 => return Err(Error::NotFound),
            401 => return Err(Error::Restricted),
            _ => (),
        }
    }
    checked(page)
}
pub(super) fn post_json(web: &mut Web<'_>, url: &Url, body: &Value) -> Result<Value, Error> {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json;charset=UTF-8"),
    );
    json(&checked(web.page_with_headers(
        Method::Post(body.to_string()),
        url,
        &headers,
    )?)?)
}
pub(super) fn hidrive(link: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    let base = join(&link.url, "https://my.hidrive.com/api/")?;
    if let Some(pid) = link.url.fragment().and_then(|s| s.strip_prefix("file_id=")) {
        let id = link
            .url
            .path()
            .strip_prefix("/share/")
            .ok_or(Error::InvalidUrl)?;
        let mut info = join(&base, "share/info")?;
        info.query_pairs_mut().append_pair("id", id);
        let meta = json(&ajax(web, &info, Method::Get)?)?;
        if meta["has_password"] == true || meta["readable"] == false {
            return Err(Error::Restricted);
        }
        let token = json(&ajax(
            web,
            &join(&base, "share/token")?,
            Method::Post(info.query().ok_or(Error::Protocol)?.into()),
        )?)?;
        let mut file = join(&base, "file")?;
        file.query_pairs_mut()
            .append_pair("attachment", "true")
            .append_pair("pid", pid)
            .append_pair("access_token", field(&token["access_token"])?);
        return Ok(Item::new(pid, None, Some(file.as_str())));
    }
    let fields = if download {
        "name,type,size,ttl,remaining,mime_type,download_code"
    } else {
        "name,type,size,ttl,remaining,mime_type"
    };
    let body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("id", &link.fid)
        .append_pair("fields", fields)
        .finish();
    let meta = json(&ajax(
        web,
        &join(&base, "sharelink/info")?,
        Method::Post(body),
    )?)?;
    let name = hostweb::text::url_name(field(&meta["name"])?).ok_or(Error::Protocol)?;
    let file = if let Some(code) = meta["download_code"].as_str().filter(|s| !s.is_empty()) {
        let mut file = join(&base, "sharelink/download")?;
        file.query_pairs_mut()
            .append_pair("id", &link.fid)
            .append_pair("download_code", code);
        file
    } else {
        join(
            &base,
            &format!("https://www.hidrive.strato.com/wget/{}", link.fid),
        )?
    };
    Ok(Item::new(name, meta["size"].as_u64(), Some(file.as_str())))
}
pub(super) fn mediaset(link: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    if link.fid.is_empty() || link.url.path().starts_with("/player/") {
        return Err(Error::NotFound);
    }
    let meta = get(
        web,
        &join(
            &link.url,
            &format!(
                "https://plr.video.mediaset.it/html/metainfo.sjson?id={}",
                link.fid
            ),
        )?,
    )?;
    if meta.body.trim() == "{}" {
        return Err(Error::NotFound);
    }
    let data = json(&meta)?;
    let mut name = decode(field(&data["title"])?.trim());
    if let Some(d) = data["production-date"]
        .as_str()
        .and_then(|s| NaiveDate::parse_from_str(s, "%d/%m/%Y").ok())
    {
        name = format!("{d}_video_mediaset_it_{name}");
    }
    let config = get(
        web,
        &join(
            &link.url,
            "https://www.video.mediaset.it/player/js/mediaset/Configuration.js",
        )?,
    )?;
    let selector = if rx!(r"CDN_SELECTOR_URL\s*=[^;]*mediaset\.net").is_match(&config.body) {
        "cdnsel01.mediaset.net/GetCdn.aspx"
    } else {
        "cdnselector.xuniplay.fdnames.com/GetCDN.aspx"
    };
    let page = get(
        web,
        &join(
            &link.url,
            &format!("https://{selector}?format=json&streamid={}", link.fid),
        )?,
    )?;
    let data = json(&page)?;
    let media = data["videoList"]
        .as_array()
        .ok_or(Error::Protocol)?
        .iter()
        .filter_map(Value::as_str)
        .take(3)
        .last()
        .ok_or(Error::Protocol)?;
    if rx!(r"Error400|error/Not_Available.mp4").is_match(media)
        || page.body.contains("Cartello_NotAvailable.wmv")
    {
        if download {
            return Err(Error::Restricted);
        }
        return Ok(Item::new(format!("[GEOBLOCKED]{name}.mp4"), None, None));
    }
    let ext = first(rx!(r"(\.[a-z0-9]{2,5})(?:\?|$)"), media).unwrap_or(".mp4");
    Ok(Item::new(format!("{name}{ext}"), None, Some(media)))
}
fn date(ms: i64) -> Result<String, Error> {
    Ok(DateTime::from_timestamp_millis(ms)
        .ok_or(Error::Protocol)?
        .with_timezone(&Local)
        .format("%Y-%m-%d")
        .to_string())
}
pub(super) fn dlive(link: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    let data = post_json(
        web,
        &join(&link.url, "https://graphigo.prd.dlive.tv/")?,
        &json!({"operationName":"PastBroadcastPage","variables":{"permlink":link.fid,"commentsFirst":20,"topContributionsFirst":10,"isLoggedIn":false},"extensions":{"persistedQuery":{"version":1,"sha256Hash":"7e87892585655973d4a7659b3bc3cbdcbbbc2e2bd0b45367e2d42245ea9a1184"}}}),
    )?;
    let video = &data["data"]["pastBroadcastV2"];
    if !data["errors"].is_null() || video.is_null() {
        return Err(Error::NotFound);
    }
    let name = if let Ok(title) = field(&video["title"]) {
        let ms = video["createdAt"]
            .as_i64()
            .or_else(|| video["createdAt"].as_str()?.parse().ok())
            .ok_or(Error::Protocol)?;
        format!(
            "{}_{}_{title}.mp4",
            field(&video["creator"]["username"])?,
            date(ms)?
        )
    } else {
        format!("{}.mp4", link.fid)
    };
    if download {
        let playback = field(&video["playbackUrl"]).map_err(|_| Error::NotFound)?;
        if !rx!(r"\.mp4(?:\?|$)").is_match(playback) {
            return Err(Error::Unsupported);
        }
        return Ok(Item::new(name, None, Some(playback)));
    }
    Ok(Item::new(name, None, None))
}
pub(super) fn facecast(link: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    let now = chrono::Utc::now().timestamp_millis();
    let servers = json(&get(
        web,
        &join(
            &link.url,
            &format!("https://facecast.net/ajaj/get_servers?_t={now}"),
        )?,
    )?)?;
    let host = field(&servers[0]["src"])?;
    let meta = json(&get(
        web,
        &join(
            &link.url,
            &format!("https://{host}/eventdata?code={}&ref=&_={now}", link.fid),
        )?,
    )?)?;
    if meta.get("error").is_some() {
        return Err(Error::NotFound);
    }
    let start = meta["date_plan_start_ts"]
        .as_i64()
        .and_then(|v| v.checked_mul(1000))
        .ok_or(Error::Protocol)?;
    let name = if let Some(title) = meta["name"].as_str() {
        format!("{}_{title}.mp4", date(start)?)
    } else {
        format!("{}.mp4", link.fid)
    };
    if download {
        if start > now {
            return Err(Error::RateLimited(Some(Duration::from_millis(
                start.abs_diff(now),
            ))));
        }
        return Err(Error::Unsupported);
    }
    Ok(Item::new(name, None, None))
}
pub(super) fn wistia(link: &Link, web: &mut Web<'_>) -> Result<Item, Error> {
    let p = get(
        web,
        &join(
            &link.url,
            &format!("https://fast.wistia.com/embed/medias/{}.jsonp", link.fid),
        )?,
    )?;
    let data: Value =
        serde_json::from_str(first(rx!(r"(\{.+\})"), &p.body).ok_or(Error::NotFound)?)
            .map_err(|_| Error::Protocol)?;
    if data["error"] == true || data["error"] == "true" {
        return Err(Error::NotFound);
    }
    let m = &data["media"];
    let mut best = None;
    let mut bytes = 0;
    for a in m["assets"].as_array().ok_or(Error::Protocol)? {
        let n = a["size"].as_u64().unwrap_or_default();
        if n > bytes
            && let Ok(url) = field(&a["url"])
            && !rx!(r"hls|dash").is_match(a["type"].as_str().unwrap_or_default())
            && !rx!(r"\.(m3u8|mpd)(?:\?|$)").is_match(url)
        {
            best = Some(url);
            bytes = n;
        }
    }
    let url = best.ok_or(Error::Unsupported)?;
    if !rx!(r"[a-z0-9]+\.bin(?:\?|$)").is_match(url) {
        return Err(Error::Protocol);
    }
    Ok(Item::new(
        format!(
            "{}.mp4",
            decode(m["name"].as_str().unwrap_or(&link.fid)).trim()
        ),
        Some(bytes),
        Some(url),
    ))
}
pub(super) fn wiki(link: &Link, web: &mut Web<'_>) -> Result<Item, Error> {
    let title = percent_encoding::percent_decode_str(&link.fid)
        .decode_utf8()
        .map_err(|_| Error::InvalidUrl)?;
    let mut api = join(
        &link.url,
        "/w/api.php?action=query&format=json&prop=imageinfo",
    )?;
    api.query_pairs_mut().append_pair("titles",&title).append_pair("iiprop","timestamp|url|size|mime|mediatype|extmetadata").append_pair("iiextmetadatafilter","DateTime|DateTimeOriginal|ObjectName|ImageDescription|License|LicenseShortName|UsageTerms|LicenseUrl|Credit|Artist|AuthorCount|GPSLatitude|GPSLongitude|Permission|Attribution|AttributionRequired|NonFree|Restrictions").append_pair("iiextmetadatalanguage","en").append_pair("uselang","content").append_pair("smaxage","300").append_pair("maxage","300");
    let data = json(&get(web, &api)?)?;
    let page = data["query"]["pages"]
        .as_object()
        .and_then(|m| m.values().next())
        .ok_or(Error::NotFound)?;
    let info = &page["imageinfo"][0];
    if page.get("invalid").is_some() || info.is_null() {
        return Err(Error::NotFound);
    }
    let mut name = title
        .split_once(':')
        .map_or_else(|| title.as_ref(), |(_, s)| s)
        .to_owned();
    let media = if let Ok(url) = field(&info["url"]) {
        url.to_owned()
    } else if link
        .url
        .host_str()
        .is_some_and(|h| on_domain(h, "wikipedia.org"))
    {
        name.push_str(".pdf");
        format!("/api/rest_v1/page/pdf/{}", link.fid)
    } else {
        return Err(Error::Protocol);
    };
    Ok(Item::new(name, info["size"].as_u64(), Some(&media)))
}
fn doc_link(v: &Value) -> Option<&str> {
    v["links"]
        .as_array()?
        .iter()
        .find(|a| a["rel"] == "download")?["uri"]
        .as_str()
}
pub(super) fn doc(link: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    let p = web.page(
        Method::Get,
        &join(
            &link.url,
            &format!("https://www.docdroid.net/api/document/{}", link.fid),
        )?,
    )?;
    let mut item = Item::new(&link.fid, None, None);
    if p.status != 403 {
        let root = json(&checked(p)?)?;
        let data = &root["data"];
        item.name = data["filename"].as_str().unwrap_or(&link.fid).into();
        if !download {
            return Ok(item);
        }
        if data["allow_download"] == false {
            return Err(Error::Restricted);
        }
        if let Some(url) = doc_link(data) {
            item.media = Some(url.into());
            return Ok(item);
        }
    }
    let page = get(web, &link.url)?;
    if page.url.path().contains("/password") && download {
        return Err(Error::Restricted);
    }
    if let Some(name) = first(rx!(r#"<h1 class="text-center">([^<]+)"#), &page.body)
        .or_else(|| first(rx!(r"title>([^<]+) - DocDroid"), &page.body))
    {
        item.name = decode(name);
    }
    let data = first(rx!(r"json='(\{.*?\})'"), &page.body)
        .and_then(|s| serde_json::from_str::<Value>(&decode(s)).ok());
    item.media = data
        .as_ref()
        .and_then(doc_link)
        .or_else(|| {
            first(
                rx!(r#"(https?://[^/"']+/file/download/[^"']+)"#),
                &page.body,
            )
        })
        .map(str::to_owned);
    Ok(item)
}
