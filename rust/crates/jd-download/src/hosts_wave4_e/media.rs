use super::{
    Duration, Error, HeaderMap, HeaderValue, Item, Link, MAX_CHUNKS, Method, Page, Url, Value, Web,
    decode, delay, field, first, get, header, hostweb, join, json, number, rx, status, validate,
    web,
};
use web::{restrictions, special};

pub(super) fn read(
    link: &Link,
    web: &mut Web<'_>,
    item: &mut Item,
    download: bool,
) -> Result<(), Error> {
    let mut headers = HeaderMap::new();
    match link.site {
        "lixstream.com" => return lix(link, web, item, download),
        "vizey.co" => {
            let url = join(
                &link.url,
                &format!(
                    "https://vizey.co/api/videos/public?id={}&noCount=true",
                    link.key
                ),
            )?;
            let v = json(&get(web, &url)?.body)?;
            if v["success"] == false {
                return Err(Error::NotFound);
            }
            let video = &v["video"];
            field(video, "filename")?.clone_into(&mut item.info.name);
            item.info.size = number(&video["size"]);
            if download {
                item.direct(&url, field(video, "url")?)?;
            }
            return Ok(());
        }
        "novelcool.com" => {
            headers.insert(header::ACCEPT_LANGUAGE, HeaderValue::from_static("en"));
        }
        "streamup.ws" => {
            headers.insert(
                header::REFERER,
                HeaderValue::from_str(&format!("https://streamup.ws/v/{}", link.key))
                    .map_err(|_| Error::InvalidUrl)?,
            );
        }
        _ => (),
    }
    let p = validate(web.page_with_headers(Method::Get, &link.url, &headers)?)?;
    let b = &p.body;
    restrictions(b)?;
    match link.site {
        "novelcool.com" => novel(link, web, item, &p, download),
        "slideshare.net" => slides(link, web, item, &p, download),
        "bibeltv.de" => bibel(link, web, item, &p, download),
        "vidsonic.net" => {
            item.metadata(
                first(rx!(r#"class=["']video-title["'][^>]*>([^<]+)"#), b),
                None,
            );
            if download {
                let embed = get(web, &join(&p.url, &format!("/e/{}", link.key))?)?;
                restrictions(&embed.body)?;
                if !embed.body.contains("_0x1") {
                    return Err(Error::Protocol);
                }
                return Err(Error::Unsupported);
            }
            Ok(())
        }
        "streamup.ws" => {
            if b.encode_utf16().count() <= 100 {
                return Err(Error::NotFound);
            }
            if let Some(title) = first(rx!(r"<title>([^<]+)"), b) {
                item.info.name = mp4(&decode(title));
            }
            if download {
                if !b.contains("streaming_url") {
                    let api = get(
                        web,
                        &join(&p.url, &format!("/ajax/stream?filecode={}", link.key))?,
                    )?;
                    field(&json(&api.body)?, "streaming_url")?;
                }
                return Err(Error::Unsupported);
            }
            Ok(())
        }
        _ => Err(Error::InvalidUrl),
    }
}
fn mp4(name: &str) -> String {
    let name = rx!(r"\.(?:mp4|m3u8)$").replace_all(name.trim(), "");
    if name.to_ascii_lowercase().ends_with(".mp4") {
        name.into_owned()
    } else {
        format!("{name}.mp4")
    }
}
fn probe(web: &Web<'_>, item: &mut Item) -> Result<(), Error> {
    let url = item.media.as_ref().ok_or(Error::Protocol)?;
    let reply = special(
        web,
        item.info.site,
        url,
        http::Method::HEAD,
        HeaderMap::new(),
        String::new(),
    )?;
    status(reply.status().as_u16())?;
    if reply
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|s| s.contains("html"))
    {
        return Err(Error::Protocol);
    }
    item.info.size = reply
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|h| h.to_str().ok()?.parse().ok());
    Ok(())
}
fn novel(
    link: &Link,
    web: &Web<'_>,
    item: &mut Item,
    p: &Page,
    download: bool,
) -> Result<(), Error> {
    let b = &p.body;
    let page = first(rx!(r"-(\d+)\.html$"), link.url.path()).ok_or(Error::Protocol)?;
    let chapter = first(rx!(r#"cur_chapter_id\s*=\s*["'](\d+)"#), b);
    if let (Some(book), Some(ch)) = (first(rx!(r#"cur_book_id\s*=\s*["'](\d+)"#), b), chapter) {
        item.info.id = format!("novelcool://book/{book}/chapter/{ch}/page/{page}");
    }
    let no = first(
        rx!(r"(?:Chapter|Cap-tulo|Capitulo)-([0-9-]+)"),
        link.url.path(),
    );
    let series = first(
        rx!(r#"ifont-arrow-left ifont-white ifont-small["']></span>([^<]+)"#),
        b,
    );
    let prefix = match (no, series) {
        (Some(n), Some(s)) => format!("{} - {}", decode(s.trim()), n.replace('-', ".")),
        (Some(n), _) => n.replace('-', "."),
        _ => chapter.unwrap_or(&link.key).to_owned(),
    };
    item.info.name = format!("{prefix} - {page}.webp");
    if let Some(src) = first(rx!(r#"id=["']manga_picid_1["'][^>]*src=["']([^"']+)"#), b) {
        item.direct(&p.url, src)?;
        if !download {
            probe(web, item)?;
        }
    }
    Ok(())
}
fn slides(
    link: &Link,
    web: &mut Web<'_>,
    item: &mut Item,
    p: &Page,
    download: bool,
) -> Result<(), Error> {
    let b = &p.body;
    if rx!(
        r"Sorry! We could not find|Don't worry, we will help you|404 error\. Page Not Found|Uploaded Content Removed"
    ).is_match(b) {
        return Err(Error::NotFound);
    }
    let data = first(rx!(r"slideshare_object,\s*(\{.*?\})\s*\);"), b)
        .map(json)
        .transpose()?
        .unwrap_or_default();
    let show = &data["slideshow"];
    let fallback = link.key.replace('/', " - ");
    let title = decode(
        show["title"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(&fallback)
            .trim(),
    );
    if !show["type"]
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case("video"))
    {
        item.info.name = format!("{title}.pdf");
        return if download {
            Err(Error::AccountRequired)
        } else {
            Ok(())
        };
    }
    item.info.name = format!("{title}.mp4");
    item.info.max_chunks = MAX_CHUNKS;
    let key = first(rx!(r"embed_code/key/([a-z0-9]+)"), b).ok_or(Error::Protocol)?;
    let embed = get(
        web,
        &join(&p.url, &format!("/slideshow/embed_code/key/{key}"))?,
    )?;
    let src = first(rx!(r#"(//[^<>"'\s]+\.mp4)"#), &embed.body).ok_or(Error::Protocol)?;
    let hd = src.replace("SD.mp4", "HD.mp4");
    item.direct(&embed.url, &hd)?;
    match probe(web, item) {
        Err(Error::Restricted) if hd.ends_with("HD.mp4") => {
            item.direct(&embed.url, &hd.replace("HD.mp4", "SD.mp4"))?;
            probe(web, item)
        }
        result => result,
    }
}
fn bibel(
    link: &Link,
    web: &Web<'_>,
    item: &mut Item,
    p: &Page,
    download: bool,
) -> Result<(), Error> {
    let b = &p.body;
    let internal =
        if let Some(raw) = first(rx!(r#"<script id="__NEXT_DATA__"[^>]*>(.*?)</script>"#), b) {
            let data = json(raw).map_err(|_| Error::NotFound)?;
            if data["isFallback"] == true {
                return Err(delay(300));
            }
            let v = data
                .pointer("/props/pageProps/videoPageData/videos/0")
                .ok_or(Error::NotFound)?;
            item.info.name = mp4(v["name"]
                .as_str()
                .or_else(|| v["title"].as_str())
                .unwrap_or(&link.key));
            number(&v["id"]).ok_or(Error::NotFound)?
        } else {
            let plain = b.replace("\\\"", "\"");
            if let Some(title) = first(rx!(r#"og:title["'][^>]*content=["']([^"']+)"#), b) {
                item.info.name = mp4(decode(title).trim_end_matches(" | Bibel TV"));
            }
            first(rx!(r#""video"\s*:\s*\{\s*"id":(\d+)"#), &plain)
                .or_else(|| first(rx!(r#""id":(\d+),"active":true,"crn":"\d+""#), &plain))
                .and_then(|n| n.parse().ok())
                .ok_or(Error::NotFound)?
        };
    let mut h = HeaderMap::new();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain;charset=UTF-8"),
    );
    h.insert(header::ACCEPT, HeaderValue::from_static("text/x-component"));
    h.insert(
        header::ORIGIN,
        HeaderValue::from_static("https://www.bibeltv.de"),
    );
    h.insert(
        "next-action",
        HeaderValue::from_static("c54a3b3c4f2e8c51ff2fa76e05af1af5338d7f9e"),
    );
    let reply = special(
        web,
        link.site,
        &link.url,
        http::Method::POST,
        h,
        serde_json::json!([internal, link.key]).to_string(),
    )?;
    status(reply.status().as_u16())?;
    let body = hostweb::read_text(reply)?;
    let raw = body
        .lines()
        .find_map(|s| s.trim().strip_prefix("1:"))
        .ok_or(Error::Protocol)?;
    let v = json(raw)?;
    if v["drm"] == true || v["drm"] == "true" {
        return Err(Error::Restricted);
    }
    let list = v
        .pointer("/video/editions/0/videoUrls")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
        .ok_or(Error::NotFound)?;
    let best = list
        .iter()
        .filter(|a| a["type"] == "video/mp4" || a["type\\n"] == "video/mp4")
        .filter_map(|a| {
            Some((
                number(&a["width"]).unwrap_or(0),
                a["url"].as_str().or_else(|| a["src"].as_str())?,
            ))
        })
        .max_by_key(|(width, _)| *width);
    if let Some((_, url)) = best {
        item.direct(&p.url, url)?;
    } else if download {
        return Err(Error::Unsupported);
    }
    Ok(())
}
fn lix(link: &Link, web: &mut Web<'_>, item: &mut Item, download: bool) -> Result<(), Error> {
    let mut h = HeaderMap::new();
    h.insert(
        header::REFERER,
        HeaderValue::from_str(link.url.as_str()).map_err(|_| Error::InvalidUrl)?,
    );
    let base = join(&link.url, "https://api.lixstreamingcaio.com/v2/s/")?;
    let (url, post) = if let Some((_, uid)) = link.url.query_pairs().next() {
        (
            join(&base, &format!("home/resource/{uid}/{}", link.key))?,
            false,
        )
    } else {
        h.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        (join(&base, &format!("home/resources/{}", link.key))?, true)
    };
    let v = lix_request(web, &url, &h, post)?;
    let file = v["files"]
        .as_array()
        .ok_or(Error::Protocol)?
        .first()
        .ok_or(Error::NotFound)?;
    item.info.name = mp4(field(file, "display_name")?);
    item.info.size = number(&file["size"]);
    if !download {
        return Ok(());
    }
    let uid = number(&v["suid"])
        .or_else(|| {
            first(rx!(r"xbox-streaming/(\d+)"), file["thumbnail"].as_str()?)?
                .parse()
                .ok()
        })
        .ok_or(Error::Protocol)?;
    let mut asset = join(&base, "assets/f")?;
    asset
        .query_pairs_mut()
        .append_pair("id", field(file, "id")?)
        .append_pair("uid", &uid.to_string());
    h.remove(header::CONTENT_TYPE);
    let response = lix_request(web, &asset, &h, false)?;
    let raw = field(&response, "url")?;
    if !raw.starts_with("https://") {
        return Err(Error::Unsupported);
    }
    item.direct(&asset, raw)
}
fn lix_request(web: &mut Web<'_>, url: &Url, h: &HeaderMap, post: bool) -> Result<Value, Error> {
    for n in 0..=5 {
        let m = if post {
            Method::Post(String::new())
        } else {
            Method::Get
        };
        let p = web.page_with_headers(m, url, h)?;
        if p.status != 400 {
            return json(&validate(p)?.body);
        }
        if n < 5 {
            web.api.pause(Duration::from_millis(150));
        }
    }
    Err(delay(900))
}
