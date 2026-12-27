use super::{
    Error, Item, Link, Method, Page, Value, Web, checked, decode, delay, first, forms, get, join,
    json, rx, size, url_name,
};

fn item(name: Option<&str>, fallback: &str, bytes: Option<&str>, url: Option<&str>) -> Item {
    Item {
        name: decode(name.unwrap_or(fallback)),
        size: bytes.and_then(|s| size(s, None)),
        media: url.map(decode).into_iter().collect(),
    }
}

pub(super) fn read(l: &Link, w: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    let mut page = w.page(Method::Get, &l.url)?;
    if l.site == "scribd.com" {
        for _ in 0..5 {
            if page.status != 400 {
                break;
            }
            page = w.page(Method::Get, &l.url)?;
        }
        if page.status == 500 || rx!(r"/(?:removal|deleted)/").is_match(page.url.path()) {
            return Err(Error::NotFound);
        }
    }
    let p = checked(page)?;
    let b = &p.body;
    let id = l.fid.as_str();
    let out = match l.site {
        "scribd.com" => return scribd(l, &p, download),
        "pornhost.com" => pornhost(id, b, download)?,
        "furaffinity.net" => fur(id, &p, download)?,
        "upskirt.tv" => upskirt(id, &p, w, download)?,
        "jumploads.com" => jump(l, b, download)?,
        "cloudfam.io" => cloud(l, &p, w, download)?,
        "zincdrive.com" | "jioupload.com" => forms::read(l, &p, w, download)?,
        "filemirage.com" => item(
            first(rx!(r#"class=["']d-block["'][^>]*>([^<]+)"#), b),
            id,
            first(rx!(r#"d-block mt-4["']>\(([^)]+)"#), b),
            first(rx!(r"(/file/direct/[a-f0-9-]+)"), b),
        ),
        "loadme.cc" => {
            let direct = first(rx!(r"(/download/[a-f0-9]{20})"), b);
            let paid = rx!(r"price:|Get access to this file for only|This file is (?:available only for|a part of a bundle)").is_match(b);
            if download && direct.is_none() && paid {
                return Err(Error::AccountRequired);
            }
            item(
                first(rx!(r"File name:?\s*</strong>([^<]+)"), b),
                id,
                first(rx!(r"Size:?\s*</strong>([^<]+)"), b),
                direct,
            )
        }
        "bigshare.io" => item(
            first(rx!(r"<title>([^<]+\.mp4) watch on "), b)
                .or_else(|| first(rx!(r#"/thumbnails/([^"']+\.mp4)\.jpg"#), b)),
            &format!("{id}.mp4"),
            None,
            first(rx!(r#"url:\s*["'](https?://[^"']+\.mp4(?:\?[^"']*)?)"#), b),
        ),
        _ => return Err(Error::InvalidUrl),
    };
    if download && out.media.is_empty() && rx!(r"\.(?:m3u8|mpd)\b").is_match(&p.body) {
        return Err(Error::Unsupported);
    }
    Ok(out)
}

fn scribd(l: &Link, p: &Page, download: bool) -> Result<Item, Error> {
    if download {
        return Err(Error::AccountRequired);
    }
    let v = first(
        rx!(r#"data-hypernova-key=["']doc_page["'][^>]*>[^{}]*(\{[^<]*\})"#),
        &p.body,
    )
    .and_then(|s| serde_json::from_str::<Value>(s).ok())
    .unwrap_or_default();
    let doc = v
        .pointer("/page/word_document")
        .unwrap_or_else(|| &v["wordDocument"]);
    let formats = doc["formats"].as_array();
    let format = formats.and_then(|f| {
        f.iter()
            .find(|f| f["extension"] == "pdf")
            .or_else(|| f.last())
    });
    let ext = format
        .and_then(|f| f["extension"].as_str())
        .unwrap_or("pdf");
    let bytes = format.and_then(|f| size(&f["filesize"].to_string(), None));
    let title = doc["title"].as_str().or_else(|| {
        p.url
            .path()
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .filter(|s| *s != l.fid)
    });
    let mut name = l.fid.clone();
    if let Some(t) = title {
        name.push('-');
        name.push_str(decode(t).trim());
    }
    Ok(Item::new(format!("{name}.{ext}"), bytes, None))
}

fn pornhost(id: &str, b: &str, download: bool) -> Result<Item, Error> {
    if rx!(r"gallery not found|You will be redirected to").is_match(b)
        || !rx!(r#"class=["']report button["']"#).is_match(b)
    {
        return Err(Error::NotFound);
    }
    if download && rx!(r"The movie needs to be converted first").is_match(b) {
        return Err(delay(1800));
    }
    let image = first(
        rx!(r#"class=["']image["'][^>]*>\s*<img src=["']([^"']+)"#),
        b,
    );
    let direct = if id.contains('/') {
        image.or_else(|| {
            first(
                rx!(r#"["'](https?://file\d+\.pornhost\.com/\d+/[^"']+)"#),
                b,
            )
        })
    } else {
        first(rx!(r#"["'](https?://cdn\d+\.dl\.pornhost\.com/[^"']+)"#),b)
.or_else(||first(rx!(r#"(?:file:\s*|class="download button"[^>]*href=|<source\s+src=)["']([^"']+)"#),b)).or(image)
    };
    let ext = if image.is_some() && direct == image || id.contains('/') {
        "jpg"
    } else {
        "mp4"
    };
    let title = first(rx!(r#"class=["']video-title["'][^>]*>([^<]+)"#), b).unwrap_or(id);
    Ok(item(None, &format!("{}.{ext}", title.trim()), None, direct))
}

fn fur(id: &str, p: &Page, download: bool) -> Result<Item, Error> {
    let b = &p.body;
    if !p.url.path().contains(id) || rx!(r"<(?:title|h2)>\s*System Error").is_match(b) {
        return Err(Error::NotFound);
    }
    if download && rx!(r"registered users only|Mature or Adult").is_match(b) {
        return Err(Error::AccountRequired);
    }
    let direct = first(
        rx!(r#"class=["']download fullsize["']>\s*<a href=["']([^"']+)"#),
        b,
    )
    .or_else(|| first(rx!(r#"data-fullview-src=["']([^"']+)"#), b))
    .or_else(|| first(rx!(r#"["']([^"']+/download/[^"']+)["']"#), b));
    let name = direct
        .and_then(|raw| p.url.join(raw).ok())
        .and_then(|u| url_name(u.path_segments()?.next_back()?))
        .unwrap_or_else(|| format!("{id}.jpg"));
    Ok(item(None, &name, None, direct))
}

fn upskirt(id: &str, p: &Page, w: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    let slug = p
        .url
        .path()
        .split('/')
        .nth(3)
        .filter(|s| !s.is_empty())
        .unwrap_or(id);
    let mut out = Item::new(format!("{}.mp4", slug.replace('-', " ")), None, None);
    if download {
        let url = join(&p.url, "https://api.upskirt.tv/hls")?;
        let v = json(&checked(w.page(Method::Post(format!("id={id}")), &url)?)?)?;
        let best = v["mp4"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|q| {
                let src = q["src"].as_str()?;
                let re = rx!(r"(\d+)p");
                let height = q["title"]
                    .as_str()
                    .and_then(|s| first(re, s))
                    .or_else(|| first(re, src))
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or_default();
                Some((height, src))
            })
            .max_by_key(|q| q.0)
            .ok_or(Error::Unsupported)?;
        out.media.push(best.1.into());
    }
    Ok(out)
}

fn jump(l: &Link, b: &str, download: bool) -> Result<Item, Error> {
    if rx!(r"no longer available|file has been removed because").is_match(b) {
        return Err(Error::NotFound);
    }
    let fallback = l
        .url
        .path()
        .split('/')
        .nth(3)
        .filter(|s| !s.is_empty())
        .unwrap_or(&l.fid);
    let mut out = item(
        first(rx!(r#"filename[^"']*["'][^>]*>([^<]+)"#), b),
        fallback,
        first(rx!(r#"filesize[^"']*["'][^>]*>([^<]+)"#), b),
        first(rx!(r#"href=["']((?:https?://[^/]+)?/dl/[^"']+)"#), b),
    );
    if !download {
        return Ok(out);
    }
    if rx!(r"passwordLockedFile|requested is Private").is_match(b) {
        return Err(Error::Restricted);
    }
    let premium = rx!(r"Max Filesize Limit Reached|As a Free user you can download file up|only for premium user|premium only user|dlsize").is_match(b);
    if premium {
        return Err(Error::AccountRequired);
    }
    if out.media.is_empty() {
        let raw = first(rx!(r#"(?:freeaccess|data-srv)\s*=\s*["']([^"']+)"#), b)
            .ok_or(Error::Protocol)?;
        let token =
            first(rx!(r#"(?:freetoken|data-dl)\s*=\s*["']([^"']+)"#), b).ok_or(Error::Protocol)?;
        let server = percent_encoding::percent_decode_str(raw)
            .decode_utf8()
            .map_err(|_| Error::Protocol)?;
        out.media
            .push(format!("{server}download.php?accesstoken={token}"));
    }
    Ok(out)
}

fn cloud(l: &Link, start: &Page, w: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    let id = &l.fid;
    let scan = |b: &str| {
        item(
            first(rx!(r#"title=["']([^"']+)"#), b),
            id,
            first(rx!(r#"File size\s*</p>\s*<p[^>]*>([^<]+)"#), b)
                .or_else(|| first(rx!(r#"hard-drive["'][^>]*></i>([^<]+)"#), b)),
            None,
        )
    };
    if rx!(r"The file you are looking for does not exist").is_match(&start.body) {
        return Err(Error::NotFound);
    }
    let mut out = scan(&start.body);
    if download {
        let re = rx!(r#"["'](/redirection\d*\.php\?slug=[^"']+)"#);
        let raw = first(re, &start.body).ok_or(Error::Protocol)?;
        let mut page = get(w, &join(&start.url, &decode(raw))?)?;
        for _ in 0..5 {
            let Some(path) = first(re, &page.body) else {
                break;
            };
            page = get(w, &join(&page.url, &decode(path))?)?;
        }
        if let Some(path) = first(rx!(r#"["'](/[^"']+\?step=2[^"']*)"#), &page.body)
            .filter(|s| s.starts_with(&format!("/{id}?")))
        {
            page = get(w, &join(&page.url, &decode(path))?)?;
        }
        let last = scan(&page.body);
        if last.name != *id {
            out.name = last.name;
        }
        out.size = last.size.or(out.size);
        out.media.push(format!("/download_handler.php?slug={id}"));
    }
    Ok(out)
}
