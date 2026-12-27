use super::{
    Error, HeaderMap, HeaderValue, Item, Link, MAX_CHUNKS, Method, Web, decode, field, first, get,
    header, join, json, json_page, number, post_json, rx, validate, wait,
};
use base64::{Engine, engine::general_purpose::STANDARD};

fn mp4(name: &str) -> Item {
    let mut it = Item::new(decode(name).trim(), None);
    if !it.name.to_ascii_lowercase().ends_with(".mp4") {
        it.name.push_str(".mp4");
    }
    it.chunks = MAX_CHUNKS;
    it
}

pub(super) fn read(link: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    match link.host {
        "filemoon.sx" => return moon(link, web, download),
        "xtremestream.co" => return xtreme(link, web, download),
        _ => (),
    }
    let p = get(web, &link.url)?;
    let b = &p.body;
    let title = first(rx!(r"<title>([^<]+)</title>"), b);
    match link.host {
        "playhydrax.com" => {
            let Some(encoded) = first(rx!(r#"const datas\s*=\s*"([^"]+)""#), b) else {
                return Err(
                    if rx!(r"No playable sources found|not found|deleted|removed").is_match(b) {
                        Error::Missing
                    } else {
                        Error::Invalid
                    },
                );
            };
            let bytes = STANDARD.decode(encoded).map_err(|_| Error::Invalid)?;
            let envelope: String = bytes.into_iter().map(char::from).collect();
            let data: serde_json::Value =
                serde_json::from_str(&envelope).map_err(|_| Error::Invalid)?;
            field(&data, "media")?;
            field(&data, "slug")?;
            number(&data["md5_id"]).ok_or(Error::Invalid)?;
            number(&data["user_id"]).ok_or(Error::Invalid)?;
            if download {
                return Err(Error::Unsupported);
            }
            Ok(mp4(title.unwrap_or(&link.id)))
        }
        "cumcams.cc" => {
            if rx!(r#"data-dmca=["'][^"']+"#).is_match(b) {
                return Err(Error::Missing);
            }
            let it = mp4(first(rx!(r#"class=["']videos__title["'][^>]*>([^<]+)"#), b)
                .or(title)
                .unwrap_or(&link.id));
            if !download {
                return Ok(it);
            }
            let token = first(
                rx!(r#"id=["']play_button["'][^>]*data-token=["']([^"']+)"#),
                b,
            )
            .ok_or(Error::Invalid)?;
            let mut url = join(&p.url, &format!("/api/video/{}", link.id))?;
            url.query_pairs_mut().append_pair("token", &decode(token));
            let api = get(web, &url)?;
            Err(if api.body.contains(".m3u8") {
                Error::Unsupported
            } else if api.body.contains("video-unavailable") {
                Error::Unavailable(300)
            } else {
                Error::Invalid
            })
        }
        _ => {
            let slug = link
                .url
                .path()
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or(&link.id);
            let fallback = rx!(r"[-+]+").replace_all(slug, " ");
            let mut it = mp4(
                first(rx!(r#"class\s*=\s*["']title["'][^>]*>([^<]+)"#), b).unwrap_or(&fallback)
            );
            if let Some(src) = first(rx!(r#"var src_d\s*=\s*["']([^"']+)"#), b) {
                it.direct(&p.url, &format!("{src}/0"))?;
            }
            Ok(it)
        }
    }
}

fn moon(link: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    let base = join(
        &link.url,
        &format!("https://bysejikuar.com/api/videos/{}/", link.id),
    )?;
    let details = json_page(web.page(Method::Get, &join(&base, "details")?)?)?;
    let mut it = mp4(field(&details, "title")?);
    let list = json_page(web.page(Method::Get, &join(&base, "downloads")?)?)?;
    let options = list["options"].as_array().ok_or(Error::Invalid)?;
    let best = options.iter().max_by_key(|v| number(&v["size_bytes"]));
    it.size = best.and_then(|v| number(&v["size_bytes"]));
    if !download {
        return Ok(it);
    }
    let quality = &best.ok_or(Error::Unavailable(300))?["quality"];
    if list["recaptcha_required"] == true {
        return Err(Error::Captcha);
    }
    let seconds = number(&list["countdown_seconds"]).ok_or(Error::Invalid)?;
    if seconds >= 500 {
        return Err(Error::Invalid);
    }
    let countdown = post_json(
        web,
        &join(&base, "downloads/countdown")?,
        &json!({}),
        HeaderMap::new(),
    )?;
    let token = field(&countdown, "countdown_token")?;
    wait(web, seconds)?;
    let auth = post_json(
        web,
        &join(&base, "downloads/authorize")?,
        &json!({"countdown_token":token,"quality":quality}),
        HeaderMap::new(),
    )?;
    it.direct(
        &base,
        &format!("/api/videos/stream/{}", field(&auth, "token")?),
    )?;
    Ok(it)
}

fn xtreme(link: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    let mut h = HeaderMap::new();
    h.insert(
        header::REFERER,
        HeaderValue::from_static("https://tube.perverzija.com/"),
    );
    let p = validate(web.page_with_headers(Method::Get, &link.url, &h)?)?;
    if p.body.len() <= 100 {
        return Err(Error::Missing);
    }
    let name = first(rx!(r#"var video_title\s*=\s*.(.*?)\x60;"#), &p.body)
        .or_else(|| first(rx!(r#"infoTitle:\s*"([^"]+)""#), &p.body))
        .unwrap_or(&link.id);
    let mut it = mp4(&name.replace("\\'", "'"));
    if !download {
        return Ok(it);
    }
    h.insert(
        header::REFERER,
        HeaderValue::from_static("https://glasbanjaluke.net/"),
    );
    let player = join(
        &p.url,
        &format!("https://pervm1.xtremestream.co/p/{}", link.id),
    )?;
    let b = validate(web.page_with_headers(Method::Get, &player, &h)?)?.body;
    let (Some(folder), Some(server), Some(token)) = (
        first(rx!(r#"folder:\s*"([^"]+)""#), &b),
        first(rx!(r#"xtremestream:\s*"([a-z0-9_-]+)""#), &b),
        first(rx!(r#"token=([^"&]+)"#), &b),
    ) else {
        return Err(
            if p.body.contains("XSFTK.boot") || p.body.contains(".m3u8") {
                Error::Unsupported
            } else {
                Error::Invalid
            },
        );
    };
    let mut api = join(
        &p.url,
        "https://download.xtremestream.xyz/generateLinkForPlayer",
    )?;
    api.query_pairs_mut()
        .append_pair("folder", folder)
        .append_pair("xtremestream", server)
        .append_pair("token", &decode(token));
    let v = post_json(
        web,
        &api,
        &json!({"folder":folder,"xtremestream":server}),
        HeaderMap::new(),
    )?;
    it.direct(&api, field(&v, "link")?)?;
    it.referer = Some(join(&api, &format!("https://{server}.xtremestream.co/"))?);
    Ok(it)
}
