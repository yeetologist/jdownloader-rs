use super::{
    Error, Item, Link, Method, Page, Value, Web, canonical, checked, decode, field, first, get,
    join, json, rx,
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD},
};

fn unpack(s: &str) -> Option<String> {
    [STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD]
        .iter()
        .find_map(|e| String::from_utf8(e.decode(s).ok()?).ok())
}
pub(super) fn mp4(title: &str) -> String {
    let s = decode(title.trim());
    if s.to_ascii_lowercase().ends_with(".mp4") {
        s
    } else {
        format!("{s}.mp4")
    }
}
pub(super) fn og(body: &str) -> Option<&str> {
    first(
        rx!(r#"property\s*=\s*["']og:title["']\s*content\s*=\s*["']([^"']+)"#),
        body,
    )
}
fn source(body: &str) -> Option<&str> {
    rx!(r"<source\b[^>]*>")
        .find_iter(body)
        .filter_map(|tag| first(rx!(r#"\bsrc\s*=\s*['"]([^'"]+)"#), tag.as_str()))
        .find(|s| !rx!(r"\.(m3u8|mpd)\b").is_match(s))
}
pub(super) fn read(
    link: &mut Link,
    web: &mut Web<'_>,
    p: &Page,
    download: bool,
) -> Result<Item, Error> {
    let b = &p.body;
    let fallback = link.fid.replace('-', " ");
    let title = first(rx!(r"<title>([^<]+)"), b).unwrap_or(&fallback);
    let item = match link.site {
        "incestflix.com" => Item::new(
            mp4(&rx!(r" - (?:www\.)?incestflix\.(?:com|org)$").replace_all(title, "")),
            None,
            source(b),
        ),
        "uflash.tv" => uflash(link, web, p, download)?,
        "bdsmstreak.com" => {
            let slug = p
                .url
                .path()
                .rsplit('/')
                .next()
                .unwrap_or(&fallback)
                .replace('-', " ");
            Item::new(
                mp4(og(b).unwrap_or(&slug)),
                None,
                first(rx!(r#"["'](https?://[^"']+\.mp4[^"']*)["']"#), b),
            )
        }
        "aki-h.com" => {
            if !p.url.path().contains(&link.fid) {
                return Err(Error::NotFound);
            }
            if download {
                return Err(Error::Unsupported);
            }
            let name = og(b)
                .or_else(|| first(rx!(r#"class=["']uc-name["'][^>]*>([^<]+)"#), b))
                .unwrap_or(&link.fid);
            Item::new(
                mp4(name.split(" - Aki-H Hentai").next().unwrap_or(name)),
                None,
                None,
            )
        }
        "sproutvideo.com" => sprout(web, p, download)?,
        "eyny.com" => {
            let media = source(b);
            if media.is_none() && !b.contains("vid=") && !adaptive(b) {
                return Err(Error::NotFound);
            }
            Item::new(
                mp4(title
                    .split(" - Free Videos & Sex Movies - XXX Tube - EYNY")
                    .next()
                    .unwrap_or(title)),
                None,
                media,
            )
        }
        "svt.se" => svt(link, web, b, download)?,
        "superporn.com" => {
            let name = first(
                rx!(r#"global_url_video\s*=\s*['"]https?://[^/]+/video/([a-z0-9_-]+)"#),
                b,
            )
            .unwrap_or(&link.fid)
            .replace('-', " ");
            let mut ids = rx!(r"/embed/(\d+)").captures_iter(b);
            if !link.url.path().starts_with("/embed/")
                && let Some(id) = ids.next()
                && ids.all(|other| other[1] == id[1])
            {
                link.fid = id[1].to_string();
            }
            Item::new(mp4(&name), None, source(b))
        }
        "mydaddy.cc" => daddy(link, b)?,
        _ => return Err(Error::InvalidUrl),
    };
    if download && item.media.is_empty() && adaptive(b) {
        return Err(Error::Unsupported);
    }
    Ok(item)
}
fn adaptive(b: &str) -> bool {
    rx!(r"\.(?:m3u8|mpd)\b|application/(?:vnd.apple.mpegurl|dash\+xml)").is_match(b)
}
fn uflash(link: &Link, web: &mut Web<'_>, p: &Page, download: bool) -> Result<Item, Error> {
    let name = first(rx!(r"VIDEO \| ([^<]*?) \| UFLASH\.TV"), &p.body).unwrap_or(&link.fid);
    let mut media = first(rx!(r#"var\s*\w*\s*=\s*"(a[^"]+)""#), &p.body)
        .and_then(unpack)
        .filter(|v| v.contains(&link.fid));
    if p.body.contains("This is a private video") {
        if download {
            return Err(Error::AccountRequired);
        }
    } else if media.is_none() {
        let page = checked(web.page(
            Method::Post(format!("vid={}", link.fid)),
            &join(&p.url, "/ajax/getvideo")?,
        )?)?;
        media = Some(field(&json(&page)?["video_src"])?.into());
    }
    Ok(Item::new(mp4(name), None, media.as_deref()))
}
fn sprout(web: &mut Web<'_>, p: &Page, download: bool) -> Result<Item, Error> {
    let embed = first(
        rx!(r#"<iframe[^>]+src=['"](https?://videos\.sproutvideo\.com/embed/[^'"]+)"#),
        &p.body,
    );
    let inner;
    let b = if let Some(url) = embed {
        inner = get(web, &join(&p.url, &canonical(url)?)?)?;
        &inner.body
    } else {
        &p.body
    };
    let raw = first(
        rx!(r#"(?:var|const) (?:dat|videoInfo)\s*=\s*['"]([a-z0-9=_/+\-]+)"#),
        b,
    )
    .and_then(unpack)
    .ok_or(Error::Protocol)?;
    let data: Value = serde_json::from_str(&raw).map_err(|_| Error::Protocol)?;
    let media = first(rx!(r#"class=['"]hd-download['"][^>]*href=["']([^"']+)"#), b);
    if download && media.is_none() && (data["hls"] == true || data["drm"] == true) {
        return Err(Error::Unsupported);
    }
    Ok(Item::new(mp4(field(&data["title"])?), None, media))
}
fn svt(link: &mut Link, web: &mut Web<'_>, b: &str, download: bool) -> Result<Item, Error> {
    let query = first(rx!(r#""query"\s*:\s*(\{.*?\})"#), b)
        .and_then(|s| serde_json::from_str::<Value>(s).ok());
    let clean = b.replace("\\\"", "\"");
    let id = query
        .as_ref()
        .and_then(|q| {
            let n = first(rx!(r"/video/(\d+)"), link.url.path())?;
            if q["videoId"] != n {
                return None;
            }
            field(&q["id"]).or_else(|_| field(&q["modalId"])).ok()
        })
        .or_else(|| first(rx!(r#"/video/\d+[^"]*?[?&](?:modal)?Id=([a-z0-9_-]+)"#), b))
        .or_else(|| first(rx!(r#"data-video-id\s*=\s*"([^"]+)""#), b))
        .or_else(|| first(rx!(r#""videoSvtId"\s*:\s*"([^"]+)""#), &clean))
        .ok_or(Error::NotFound)?;
    if !rx!(r"^[a-z0-9_-]+$").is_match(id) {
        return Err(Error::Protocol);
    }
    link.fid = id.into();
    let data = json(&get(
        web,
        &join(&link.url, &format!("https://api.svt.se/video/{id}"))?,
    )?)?;
    if data["live"] == true {
        return Err(Error::NotFound);
    }
    if download {
        return Err(Error::Unsupported);
    }
    let prefix = data["rights"]["date"]["forDate"]
        .as_str()
        .and_then(|s| s.get(..10))
        .map(|s| format!("{s}_"))
        .unwrap_or_default();
    let title = data["programTitle"].as_str().unwrap_or_default();
    let episode = data["episodeTitle"].as_str().unwrap_or_default();
    Ok(Item::new(
        format!("{prefix}svtplay_{title}{episode}.mp4"),
        None,
        None,
    ))
}
fn daddy(link: &Link, body: &str) -> Result<Item, Error> {
    if body.chars().count() < 500 {
        return Err(Error::NotFound);
    }
    let b = body.replace("\\/", "/").replace("\\\"", "\"");
    let mut media = rx!(r#"<source[^>]*src=["']([^"']*?(\d+)\.mp4[^"']*)"#)
        .captures_iter(&b)
        .filter_map(|c| Some((c[2].parse::<u32>().ok()?, c[1].to_owned())))
        .max_by_key(|(q, _)| *q)
        .map(|(_, s)| s);
    if let Some(url) = &mut media
        && url.contains("nrpuv")
    {
        let vars = rx!(r#""nrpuv",([a-z0-9]+)\+"pubs/"\+([a-z0-9]+)"#)
            .captures(&b)
            .ok_or(Error::Protocol)?;
        let value = |key: &str| {
            rx!(r#"\b([a-z0-9]+)="([^"]+)""#)
                .captures_iter(&b)
                .find(|c| &c[1] == key)
                .map(|c| c[2].to_owned())
                .ok_or(Error::Protocol)
        };
        *url = url.replace(
            "nrpuv",
            &format!("{}pubs/{}/", value(&vars[1])?, value(&vars[2])?),
        );
    }
    Ok(Item::new(mp4(&link.fid), None, media.as_deref()))
}
