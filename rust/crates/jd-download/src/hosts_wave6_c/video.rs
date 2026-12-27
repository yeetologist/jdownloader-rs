use super::{
    Error, HeaderMap, HeaderValue, Item, Link, Method, Page, Url, Value, Web, checked, decode,
    field, first, get, join, json, rx,
};
pub(super) fn gettr(web: &mut Web<'_>, id: &str) -> Result<Item, Error> {
    let mut headers = HeaderMap::new();
    for (k, v) in [
        ("origin", "https://www.gettr.com"),
        ("referer", "https://www.gettr.com"),
    ] {
        headers.insert(k, HeaderValue::from_static(v));
    }
    let endpoint = Url::parse(&format!("https://api.gettr.com/u/live/join/{id}"))
        .map_err(|_| Error::InvalidUrl)?;
    let page = checked(web.page_with_headers(Method::Post(String::new()), &endpoint, &headers)?)?;
    let root = json(&page)?;
    let result = &root["result"];
    let stream = &result["broadcast"];
    if stream["isRemoved"] == true {
        return Err(Error::NotFound);
    }
    if stream["isLive"] == true {
        return Err(Error::Unsupported);
    }
    let time = result["timestamp"]
        .as_i64()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .ok_or(Error::Protocol)?;
    let title = field(&result["postData"]["ttl"])?;
    Ok(Item::new(
        format!("{}_{title}.mp4", time.format("%Y-%m-%d")),
        None,
        stream["url"].as_str(),
    ))
}
pub(super) fn read(
    link: &Link,
    web: &mut Web<'_>,
    page: &Page,
    download: bool,
) -> Result<Item, Error> {
    let b = &page.body;
    let id = &link.fid;
    match link.site {
        "javhd.com" => javhd(web, page, download),
        "c-span.org" => cspan(web, page, id, download),
        "empflix.com" => empflix(web, page, id, download),
        "drtuber.com" => drtuber(web, page, id),
        "cracked.com" => {
            let title =
                first(rx!(r#"name=["']?og:name["']?\s+content=["']([^"']+)"#), b).unwrap_or(id);
            let media = first(rx!(r#"<video\b[^>]*\bsrc=["']?([^"'\s>]+)"#), b);
            Ok(Item::new(
                format!("{}.mp4", decode(title).trim()),
                None,
                media,
            ))
        }
        "yuvutu.com" => {
            let title=first(rx!(r#"(?:itemprop=["']name["']|class=["']video-title-content["'])>\s*(?:<h1[^>]*>)?([^<]+)"#),b).unwrap_or(id);
            let media = first(rx!(r#"file\s*:\s*["']([^'"]+)"#), b).ok_or(Error::NotFound)?;
            let ext = first(rx!(r"\.([a-z0-9]{2,5})$"), media).unwrap_or("mp4");
            Ok(Item::new(
                format!("{}.{ext}", decode(title).trim()),
                None,
                Some(media),
            ))
        }
        _ => Err(Error::InvalidUrl),
    }
}
fn best<'a>(sources: impl Iterator<Item = (u64, &'a str)>) -> Option<&'a str> {
    sources
        .filter(|(n, url)| {
            *n > 0 && !url.is_empty() && !rx!(r"\.(m3u8|mpd)(?:[?#]|$)").is_match(url)
        })
        .max_by_key(|v| v.0)
        .map(|v| v.1)
}
fn number(v: &Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| first(rx!(r"^([0-9]+)(?:p.*)?$"), v.as_str()?)?.parse().ok())
}
fn javhd(web: &mut Web<'_>, page: &Page, download: bool) -> Result<Item, Error> {
    let u = page.url.as_str();
    let old = first(rx!(r"/id/(\d+)"), u);
    let api = first(rx!(r"player_api\?videoId=(\d+)"), &page.body)
        .or_else(|| first(rx!(r"(\d+)$"), u))
        .or_else(|| first(rx!(r"/video/(\d+)"), u));
    let path = if let Some(id) = api {
        format!("/en/player_api?videoId={id}&is_trailer=1")
    } else {
        format!("/en/player/{}?is_trailer=1", old.ok_or(Error::Protocol)?)
    };
    let data = json(&get(web, &join(&page.url, &path)?)?)?;
    let id = data["id"]
        .as_str()
        .map_or_else(|| data["id"].to_string(), String::from);
    if ![api, old, first(rx!(r"/video/(\d+)"), u)].contains(&Some(id.as_str())) {
        return Err(Error::NotFound);
    }
    let media = best(
        data["sources"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| Some((number(&s["label"])?, s["src"].as_str()?))),
    );
    if (download && media.is_none())
        || media.is_some_and(|s| s.to_ascii_lowercase().ends_with("black_cap.mp4"))
    {
        return Err(Error::Unsupported);
    }
    let fallback = first(rx!(r"/id/\d+/([a-z0-9-]+)"), u)
        .unwrap_or(&id)
        .replace('-', " ");
    let title = field(&data["title"]).unwrap_or(&fallback);
    let ext = if media.is_some_and(|s| rx!(r"\.flv(?:\?|$)").is_match(s)) {
        "flv"
    } else {
        "mp4"
    };
    Ok(Item::new(
        format!("{}.{ext}", decode(title).trim()),
        None,
        media,
    ))
}
fn cspan(web: &mut Web<'_>, page: &Page, id: &str, download: bool) -> Result<Item, Error> {
    let b = &page.body;
    let title = first(
        rx!(r#"property\s*=\s*['"]og:title['"][^>]*content\s*=\s*["']([^"<>]+)"#),
        b,
    )
    .unwrap_or(id);
    let upload = first(rx!(r#"itemprop=['"]uploadDate['"]>(\d{4}-\d\d-\d\d)"#), b)
        .map(|v| format!("{v}_"))
        .unwrap_or_default();
    let name = format!("{upload}{}.mp4", decode(title).trim());
    if !download {
        return Ok(Item::new(name, None, None));
    }
    let prog = first(rx!(r#"name=['"]progid['"]\s+value=['"](\d+)"#), b).ok_or(Error::Protocol)?;
    if b.contains(&format!("/program/program.{prog}")) && b.contains(".m3u8") {
        return Err(Error::Unsupported);
    }
    let url = join(
        &page.url,
        &format!(
            "https://www.c-span.org/assets/player/ajax-player.php?os=android&html5=program&id={prog}"
        ),
    )?;
    let data = json(&get(web, &url)?)?;
    let file = &data["video"]["files"][0];
    let media = best(
        file["qualities"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| {
                Some((
                    number(&s["bitrate"]["#text"])?,
                    s["file"]["#text"].as_str()?,
                ))
            }),
    );
    if media.is_none() && file["path"]["#text"].is_string() {
        return Err(Error::Unsupported);
    }
    Ok(Item::new(name, None, media))
}
fn empflix(web: &mut Web<'_>, page: &Page, id: &str, download: bool) -> Result<Item, Error> {
    let title = rx!(r"/([a-z0-9-]+)/video(\d+)")
        .captures_iter(&page.body)
        .find_map(|c| {
            if c.get(2)?.as_str() == id {
                Some(c.get(1)?.as_str())
            } else {
                None
            }
        })
        .or_else(|| first(rx!(r"/([^/]+)/video\d+$"), page.url.path()))
        .unwrap_or(id);
    let name = format!("{}.mp4", title.replace('-', " "));
    if !download {
        return Ok(Item::new(name, None, None));
    }
    let url = join(
        &page.url,
        &format!("https://www.empflix.com/ajax/video-player/{id}"),
    )?;
    let data = json(&get(web, &url)?)?;
    let html = field(&data["html"])?;
    let media = best(
        rx!(r#"src=["']([^"']+)["']"#)
            .captures_iter(html)
            .filter_map(|c| {
                let url = c.get(1)?.as_str();
                Some((first(rx!(r"(\d{2,})p"), url)?.parse().ok()?, url))
            }),
    );
    if media.is_none() && rx!(r"\.(m3u8|mpd)").is_match(html) {
        return Err(Error::Unsupported);
    }
    Ok(Item::new(name, None, media))
}
fn drtuber(web: &mut Web<'_>, page: &Page, id: &str) -> Result<Item, Error> {
    let original;
    let page = if page.url.path().starts_with("/embed/")
        && let Some(raw) = first(rx!(r#"target_url=(https?://[^<>"'&]+)"#), &page.body)
    {
        let mut url = join(&page.url, raw)?;
        url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
        original = get(web, &url)?;
        &original
    } else {
        page
    };
    if page.url.as_str().contains("missing=true") {
        return Err(Error::NotFound);
    }
    let title = first(
        rx!(r"<title>([^<]+?) (?:@ |- Free Porn.*?|- \d+ - )DrTuber"),
        &page.body,
    )
    .or_else(|| {
        first(
            rx!(r#"<h1 class=["'](?:name|title|hd_title)["'][^>]*>([^<]+)"#),
            &page.body,
        )
    })
    .unwrap_or(id);
    let url = join(
        &page.url,
        &format!("https://www.drtuber.com/player_config_json/?vid={id}"),
    )?;
    let data = json(&get(web, &url)?)?;
    let files = &data["files"];
    let media = field(&files["hq"]).or_else(|_| field(&files["lq"]))?;
    Ok(Item::new(
        format!("{}.mp4", decode(title).trim()),
        None,
        Some(media),
    ))
}
