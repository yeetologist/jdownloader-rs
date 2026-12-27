use super::{
    Error, HeaderMap, HeaderValue, Item, Link, Method, Page, Web, checked, decode, field, first,
    get, header, is_file, join, json, rx, size, video,
};

pub(super) fn read(link: &mut Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    match link.site {
        "mooncloud.site" => {
            if download {
                return Err(Error::AccountRequired);
            }
            let mut url = link.url.clone();
            url.query_pairs_mut().append_pair("userId", &link.fid);
            let page = get(web, &url)?;
            let bytes = json(&page)
                .ok()
                .and_then(|v| v["size"].as_u64())
                .ok_or(Error::NotFound)?;
            return Ok(Item::new(format!("{}.zip", link.fid), Some(bytes), None));
        }
        "subsource.net" => return subtitle(link, web),
        _ => (),
    }
    let page = get(web, &link.url)?;
    let body = &page.body;
    if page.url.path().ends_with("/404")
        || page.url.path().contains("/error/video_missing")
        || body.trim()=="404"
        || rx!(r">\s*(?:404 Not Found|File Not Found|Removed\.|This video doesn't exist)").is_match(body)
        || rx!(r#">\s*(?:找不到影片|Tento soubor již neexistuje)|"Video not found|class=["']alert_error"#).is_match(body)
    {
        return Err(Error::NotFound);
    }
    match link.site {
        "titulky.com" => titulky(link, web, body, download),
        "10drives.com" => drives(link, web, &page, download),
        "romulation.org" => rom(link, web, &page, download),
        "sledujteto.cz" => sledujteto(web, &page, download),
        "videq.com" => videq(link, web, &page, download),
        _ => video::read(link, web, &page, download),
    }
}
fn subtitle(link: &Link, web: &mut Web<'_>) -> Result<Item, Error> {
    let path = link.url.path();
    let api = join(&link.url, &format!("https://api.subsource.net/v1{path}"))?;
    let mut headers = HeaderMap::new();
    headers.insert(
        header::ORIGIN,
        HeaderValue::from_static("https://subsource.net"),
    );
    headers.insert(
        header::REFERER,
        HeaderValue::from_static("https://subsource.net/"),
    );
    let page = checked(web.page_with_headers(Method::Get, &api, &headers)?)?;
    let data = json(&page)?;
    let sub = &data["subtitle"];
    if sub.is_null() {
        return Err(Error::NotFound);
    }
    let token = field(&sub["download_token"])?;
    let mut media = join(&api, "/v1/subtitle/download/")?;
    media
        .path_segments_mut()
        .map_err(|()| Error::Protocol)?
        .pop_if_empty()
        .push(token);
    let title = first(rx!(r"^/subtitle/([^/]+)"), path).ok_or(Error::InvalidUrl)?;
    let id = path.rsplit('/').next().ok_or(Error::InvalidUrl)?;
    Ok(Item::new(
        format!("{title}-{id}.zip"),
        sub["size"].as_u64().filter(|s| *s > 0),
        Some(media.as_str()),
    ))
}
fn titulky(link: &Link, web: &Web<'_>, body: &str, download: bool) -> Result<Item, Error> {
    let media = first(rx!(r"(/idown\.php\?id=[0-9]+)"), body);
    if download {
        if body.contains("/captcha/captcha.php") || body.contains("downkod") {
            return Err(Error::CaptchaRequired);
        }
        if let Some(wait) =
            first(rx!(r"CountDown\(([0-9]{1,2})\)"), body).and_then(|s| s.parse().ok())
        {
            web.pause(wait)?;
        }
    }
    Ok(Item::new(format!("{}.srt", link.fid), None, media))
}
fn drives(link: &Link, web: &mut Web<'_>, page: &Page, download: bool) -> Result<Item, Error> {
    let body = &page.body;
    let mut cells = rx!(r"<td>([^<]+)")
        .captures_iter(body)
        .filter_map(|c| c.get(1).map(|m| m.as_str()));
    let name = cells
        .next()
        .or_else(|| {
            first(
                rx!(r#"<strong[^>]*margin-bottom:\s*10px;[^>]*>([^<]+)"#),
                body,
            )
        })
        .unwrap_or(&link.fid);
    let bytes = cells
        .next()
        .or_else(|| first(rx!(r"File Size:\s*([^<]+)"), body))
        .and_then(|s| size(s, None));
    let mut item = Item::new(decode(name), bytes, None);
    if download {
        let next =
            first(rx!(r#"href=["']([^"']+)["'][^>]*>\s*Continue"#), body).ok_or(Error::Protocol)?;
        let p = get(web, &join(&page.url, &decode(next))?)?;
        let media = first(rx!(r#"id=["']lsdwnbtn["'][^>]*href=["']([^"']+)"#), &p.body)
            .ok_or(Error::Protocol)?;
        item.media.push(media.into());
    }
    Ok(item)
}
fn rom(link: &Link, web: &mut Web<'_>, page: &Page, download: bool) -> Result<Item, Error> {
    if !is_file(page.url.as_str()) {
        return Err(Error::NotFound);
    }
    let b = &page.body;
    let name = first(rx!(r"Full Name\s*</strong></td>\s*<td>([^<]+)"), b).map_or_else(
        || format!("{}.7z", link.fid.rsplit('/').next().unwrap_or_default()),
        decode,
    );
    let bytes =
        first(rx!(r"Filesize\s*</strong></td>\s*<td>([^<]+)"), b).and_then(|s| size(s, None));
    let mut item = Item::new(name, bytes, None);
    if download {
        let next = first(
            rx!(r#"href=["']([^"']+)["'][^>]*>\s*<span class=["']fas fa-download icon-download"#),
            b,
        )
        .or_else(|| first(rx!(r#"["'](/roms/(?:new)?download/[^"']+)"#), b))
        .or_else(|| {
            first(
                rx!(r#"game-header_download["']>\s*<a href=["']([^"']+)"#),
                b,
            )
        })
        .ok_or(Error::Protocol)?;
        let p = get(web, &join(&page.url, &decode(next))?)?;
        if p.body.contains("alert alert-danger") {
            return Err(Error::Restricted);
        }
        item.media.push(
            first(rx!(r#"["'](https?://[^/]+/files/[^"']+)"#), &p.body)
                .ok_or(Error::Protocol)?
                .into(),
        );
    }
    Ok(item)
}
fn sledujteto(web: &mut Web<'_>, page: &Page, download: bool) -> Result<Item, Error> {
    let b = &page.body;
    let slug = first(rx!(r"/file/\d+/([^/]+)\.html"), page.url.path())
        .unwrap_or_default()
        .replace('-', " ");
    let title = video::og(b).unwrap_or(&slug);
    let suffix = first(rx!(r"(\d+\.\d{1,2} [a-z]{2,5})$"), title);
    let name = suffix
        .and_then(|s| title.strip_suffix(s))
        .unwrap_or(title)
        .trim();
    let mut item = Item::new(video::mp4(name), suffix.and_then(|s| size(s, None)), None);
    if download {
        let c = rx!(r#"init\(\s*(\d+)\s*,\s*['"](https?://[^/"']+)"#)
            .captures(b)
            .ok_or(Error::Protocol)?;
        let endpoint = join(&page.url, &format!("{}/services/add-file-link", &c[2]))?;
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        let post = Method::Post(format!(r#"{{"params":{{"id":{}}}}}"#, &c[1]));
        let p = checked(web.page_with_headers(post, &endpoint, &headers)?)?;
        let data = json(&p)?;
        let hash = field(&data["hash"])?;
        item.media.push(format!("/player/index/sledujteto/{hash}"));
    }
    Ok(item)
}
fn videq(link: &Link, web: &mut Web<'_>, page: &Page, download: bool) -> Result<Item, Error> {
    let b = &page.body;
    let name = first(rx!(r"<title>([^<]+)"), b).unwrap_or(&link.fid);
    let bytes =
        first(rx!(r#"M14 4l0 4l-6 0l0 -4[^>]*>\s*</svg>([^<]+)"#), b).and_then(|s| size(s, None));
    let mut item = Item::new(video::mp4(name), bytes, None);
    if !download {
        return Ok(item);
    }
    let base =
        first(rx!(r#"['"]videq_iframe['"],\s*['"](https://[^'"]+)"#), b).ok_or(Error::Protocol)?;
    let key = first(rx!(r#"['"]length['"],\s*['"]([a-f0-9]+)"#), b).ok_or(Error::Protocol)?;
    let frame = get(web, &join(&page.url, &format!("{base}{key}"))?)?;
    let host = first(
        rx!(r#"var baseURL\s*=\s*["'](https://[^"']+)"#),
        &frame.body,
    )
    .ok_or(Error::Protocol)?;
    let path =
        first(rx!(r#"var playerPath\s*=\s*['"]([^'"]+)"#), &frame.body).ok_or(Error::Protocol)?;
    if !path.contains("vplayer") {
        return Err(Error::Unsupported);
    }
    let player = get(web, &join(&frame.url, &format!("{host}{path}"))?)?;
    let media = first(rx!(r#""l",\s*"(https?://[^"]+)"#), &player.body)
        .map(String::from)
        .or_else(|| {
            first(rx!(r#"objectKey:\s*"([^"]+)"#), &player.body)
                .map(|s| format!("https://img.video-src.com/{s}"))
        })
        .ok_or(Error::Protocol)?;
    item.media.push(media);
    Ok(item)
}
