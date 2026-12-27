use super::{
    Error, Link, Url,
    extract::{Source, Web, read, video},
    first, manifest, rx,
};
use scraper::{Html, Selector};
use serde_json::Value;

fn attr<'a>(doc: &'a Html, selector: &str, key: &str) -> Option<&'a str> {
    doc.select(&Selector::parse(selector).ok()?)
        .find_map(|el| el.attr(key).filter(|v| !v.is_empty()))
}

fn mp4(body: &str) -> Option<&str> {
    first(
        rx!(
            r#"<source\b[^>]*?\bsrc\s*=\s*["']([^"']+)["'][^>]*?type\s*=\s*["'](?:video/)?(?:mp4|flv)["']"#
        ),
        body,
    )
}

fn best(body: &str, porn: bool) -> Option<(u32, String)> {
    let (pattern, quality, url) = if porn {
        (rx!(r#"streams["']?\s*:\s*(\[.*?\])"#), "name", "url")
    } else {
        (rx!(r#"sources["']?\s*:\s*(\[.*?\])"#), "label", "src")
    };
    let raw = first(pattern, body)?;
    let list: Vec<Value> = serde_json::from_str(raw).ok()?;
    list.iter()
        .filter_map(|entry| {
            let src = entry[url].as_str()?;
            if src.is_empty() || manifest(src) {
                return None;
            }
            let rank = match &entry[quality] {
                Value::Number(n) => u32::try_from(n.as_u64()?).ok()?,
                Value::String(s) if porn => first(rx!(r"([0-9]+)"), s)?.parse().ok()?,
                Value::String(s) => first(rx!(r"^([0-9]+)p"), s)?.parse().ok()?,
                _ if list.len() == 1 => 1,
                _ => return None,
            };
            (rank > 0).then(|| (rank, src.to_owned()))
        })
        .max_by_key(|item| item.0)
}

fn porn_source(body: &str) -> Option<(u32, String)> {
    rx!(r#"\b(720|480|360|240)p["']\s*,\s*url\s*:\s*["']([^"']+)["']"#)
        .captures_iter(body)
        .filter_map(|c| {
            Some((
                c.get(1)?.as_str().parse().ok()?,
                c.get(2)?.as_str().to_owned(),
            ))
        })
        .filter(|(_, src)| !manifest(src))
        .max_by_key(|item| item.0)
        .or_else(|| best(body, true))
}

fn porn(link: &Link, web: &mut Web<'_>) -> Result<Source, Error> {
    let mut url = link.url.clone();
    url.set_path(&link.url.path().replace("/embed/", "/"));
    let page = read(web, &url)?;
    if !page.url.path().contains(&link.fid) {
        return Err(Error::Missing);
    }
    let title = first(rx!(r#"embedURL:"[^"]+",title:"([^"]+)""#), &page.body)
        .or_else(|| first(rx!(r"<title>(.*?)(?: - PORN\.COM)?</title>"), &page.body))
        .ok_or(Error::Invalid)?;
    let (quality, src) = if let Some(choice) = porn_source(&page.body) {
        choice
    } else {
        let embed = Url::parse(&format!("https://www.porn.com/videos/embed/{}", link.fid))
            .map_err(|_| Error::Invalid)?;
        let next = read(web, &embed)?;
        porn_source(&next.body).ok_or_else(|| absent(&next.body))?
    };
    video(link, &format!("{title}.{quality}p"), Some(&src))
}

fn absent(body: &str) -> Error {
    if body.contains(".m3u8") || body.contains(".mpd") {
        Error::Unsupported
    } else {
        Error::Invalid
    }
}

fn trendy(link: &Link, body: &str) -> Result<Source, Error> {
    let re = rx!(r"/video/([a-z0-9-]+)-[0-9]+\.html");
    let title = first(re, body)
        .or_else(|| first(re, link.url.path()))
        .unwrap_or(&link.fid)
        .replace('-', " ");
    let choice = best(body, false);
    let raw = choice
        .as_ref()
        .map(|(_, s)| s.as_str())
        .or_else(|| mp4(body))
        .ok_or_else(|| absent(body))?;
    video(link, &title, Some(raw))
}

fn serve(link: &Link, body: &str) -> Result<Source, Error> {
    let doc = Html::parse_document(body);
    let fallback = link.fid.replace('-', " ");
    let title = attr(&doc, r#"[property="og:title"]"#, "content").unwrap_or(&fallback);
    let raw = first(
        rx!(r#"\burl\s*:\s*["'](https?://[^"']+\.(?:mp4|flv)\?key=[^"']+)["']"#),
        body,
    )
    .or_else(|| {
        first(
            rx!(r#"\burl\s*:\s*["'](https?://cdn[^"']+\.(?:mp4|flv)[^"']*)["']"#),
            body,
        )
    })
    .or_else(|| {
        first(
            rx!(r#"\bsrc\s*=\s*["']((?:https?:)?//cdn[^"']+)["']"#),
            body,
        )
    })
    .ok_or_else(|| absent(body))?;
    video(link, title, Some(raw))
}

pub(super) fn resolve(link: &Link, web: &mut Web<'_>) -> Result<Source, Error> {
    if link.host == "porn.com" {
        return porn(link, web);
    }
    let mut url = link.url.clone();
    url.set_fragment(None);
    let page = read(web, &url)?;
    let body = &page.body;
    let title = first(rx!(r"<title>([^<]+)</title>"), body).unwrap_or(&link.fid);
    match link.host {
        "hqq.tv" => {
            if !body.contains("function(w,i,s,e") && !body.contains("need_captcha") {
                return Err(Error::Missing);
            }
            video(link, title, None)
        }
        "trendyporn.com" => trendy(link, body),
        "wickedsick.tv" => video(
            link,
            title.trim_end_matches(" - Wicked Sick"),
            Some(mp4(body).ok_or_else(|| absent(body))?),
        ),
        "tranny.one" => video(
            link,
            first(rx!(r#"data-title=["']([^"']+)"#), body).unwrap_or(&link.fid),
            Some(first(rx!(r#"data-videolink=["']([^"']+)"#), body).ok_or_else(|| absent(body))?),
        ),
        "videosection.com" => {
            let doc = Html::parse_document(body);
            let name = attr(&doc, r#"[itemprop="name"]"#, "content").unwrap_or(&link.fid);
            let raw = attr(&doc, r#"[itemprop="contentUrl"]"#, "href").ok_or(Error::Missing)?;
            video(link, name, Some(raw))
        }
        "hentai.animestigma.com" => {
            let name = url
                .query_pairs()
                .find(|(k, _)| k == "fn")
                .map(|(_, v)| v.into_owned());
            let raw = if page.downloadable {
                page.url.as_str()
            } else {
                mp4(body).ok_or_else(|| absent(body))?
            };
            video(link, name.as_deref().unwrap_or(&link.fid), Some(raw))
        }
        "peestream.com" => {
            if !rx!(r"var MSG_ID\s*=").is_match(body) {
                return Err(Error::Missing);
            }
            let name = first(rx!(r#"var INFO_TITLE\s*=\s*("(?:[^"\\]|\\.)*")"#), body)
                .and_then(|s| serde_json::from_str::<String>(s).ok());
            video(link, name.as_deref().unwrap_or(title), None)
        }
        _ => serve(link, body),
    }
}
