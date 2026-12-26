use super::{
    Api, Error, HeaderMap, HeaderValue, Link, Method, Page, Session, Source, Url, check_media,
    decode, first, rx, validate,
};
use serde_json::Value;

type Resolved = Result<(String, Source), Error>;

fn remote(link: &Link, raw: &str, hls: bool) -> Result<Source, Error> {
    let url = link
        .url
        .join(&decode(raw).replace("\\/", "/"))
        .map_err(|_| Error::Invalid)?;
    check_media(link.host, &url)?;
    Ok(Source::Remote {
        url,
        fallback: None,
        hls,
    })
}

pub(super) fn paste(link: &Link, page: &Page) -> Resolved {
    let body = &page.body;
    if body.contains("This note either is private or has been deleted") {
        return Err(Error::Missing);
    }
    if rx!(r#"type\s*=\s*["']password["']"#).is_match(body) {
        return Err(Error::Private);
    }
    let (title, source) = match link.host {
        "pastebin.com" => {
            if !body.contains(&format!("/report/{}", link.id)) {
                return Err(Error::Missing);
            }
            let title = first(rx!(r"<h1[^>]*>([^<]+)</h1>"), body);
            (title, remote(link, &format!("/dl/{}", link.id), false)?)
        }
        "paste2.org" => {
            let list = first(
                rx!(r#"<ol class=["']highlight code["'][^>]*>(.*?)</ol>"#),
                body,
            )
            .ok_or(Error::Invalid)?;
            let lines: Vec<_> = rx!(r#"id=["']line-\d+["']>\s*<div>(.*?)</div>"#)
                .captures_iter(list)
                .filter_map(|c| c.get(1).map(|m| m.as_str()))
                .collect();
            if lines.is_empty() {
                return Err(Error::Invalid);
            }
            (None, Source::Text(lines.join("\r\n").into_bytes().into()))
        }
        _ => {
            let title = first(rx!(r#"<span class=["']note_title["'][^>]*>([^<]+)"#), body);
            let text = first(
                rx!(r#"href\s*=\s*["'](https?[^"']+)["']>\s*Download Link\s*:\s*Click Here"#),
                body,
            )
            .or_else(|| {
                first(
                    rx!(r#"<div class\s*=\s*["']plaintext[^"']*["']>([^<>]+)</div>"#),
                    body,
                )
            })
            .or_else(|| {
                first(
                    rx!(r#"<div class\s*=\s*["']richtext["']>(.*?)</div>"#),
                    body,
                )
            })
            .ok_or(Error::Invalid)?;
            (title, Source::Text(text.as_bytes().into()))
        }
    };
    Ok((
        format!("{}.txt", decode(title.unwrap_or(&link.id)).trim()),
        source,
    ))
}

pub(super) fn fc2(link: &Link, page: &Page, session: &mut Session<'_, dyn Api + '_>) -> Resolved {
    if page.body.contains("(Removed) **************")
        || page.url.path().contains("err.php")
        || !page.url.path().contains(&link.id)
    {
        return Err(Error::Missing);
    }
    let token = first(
        rx!(r#"['"]ae['"]\s*,\s*['"]([a-f0-9]{32})['"]"#),
        &page.body,
    )
    .ok_or(Error::Invalid)?;
    let key = if link.host == "video.fc2.com" {
        "x-fc2-video-access-token"
    } else {
        "x-laxd-video-access-token"
    };
    let mut headers = HeaderMap::new();
    headers.insert(
        key,
        HeaderValue::from_str(token).map_err(|_| Error::Invalid)?,
    );
    let mut request = |method: &str, query: &str| -> Result<Value, Error> {
        let url = link
            .url
            .join(&format!("/api/v3/{method}/{}?{query}", link.id))
            .map_err(|_| Error::Invalid)?;
        let page = session.page_with_headers(Method::Get, &url, &headers)?;
        validate(&page)?;
        serde_json::from_str(&page.body).map_err(|_| Error::Invalid)
    };
    let player = request("videoplayer", &format!("{token}=1&tk=&fs=0"))?;
    let data = request("videoplaylist", "sh=1&fs=0")?;
    let playlist = &data["playlist"];
    let title = player["title"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(&link.id);
    let title = match player
        .pointer("/owner/name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        Some(owner) => format!("{owner}_{title}"),
        None => title.to_owned(),
    };
    let name = decode(&title)
        .trim()
        .replace(|c: char| c.is_whitespace() || matches!(c, ':' | ','), "_");
    for quality in ["hq", "nq", "lq", "master"] {
        if let Some(raw) = playlist[quality].as_str().filter(|s| !s.is_empty()) {
            return Ok((
                format!("{name}.mp4"),
                remote(link, raw, quality == "master")?,
            ));
        }
    }
    Err(Error::Private)
}

pub(super) fn video(
    link: &Link,
    mut page: Page,
    session: &mut Session<'_, dyn Api + '_>,
) -> Resolved {
    if page.url.path().starts_with("/embedframe/")
        && let Some(path) = first(
            rx!(r#"setVideoURL\(['"](/video\.[a-z0-9-]+/[^'"]+)['"]\)"#),
            &page.body,
        )
    {
        let url = page.url.join(path).map_err(|_| Error::Invalid)?;
        page = session.page(Method::Get, &url)?;
        validate(&page)?;
    }
    let body = &page.body;
    if rx!(r"video (?:has been (?:deleted|removed)|not found)|class=.(?:deleted-video|inlineError)|Page not found|Sorry, this video is not available|We received a request to have this video deleted|Sorry but the page you requested was not found").is_match(body)
    {
        return Err(Error::Missing);
    }
    let title = first(rx!(r#""video_title_ori"\s*:\s*"([^"]+)""#), body)
        .or_else(|| first(rx!(r#""video_title"\s*:\s*"([^"]+)""#), body))
        .or_else(|| {
            first(
                rx!(r"<title>([^<]*?)\s*-\s*(?:xvideos|xnxx)\.com</title>"),
                body,
            )
        });
    let name = title.map_or_else(
        || format!("{}.mp4", link.id),
        |s| format!("{}_{}.mp4", link.id, decode(s).trim()),
    );
    for (pattern, hls) in [
        (rx!(r#"setVideoUrlHigh\(\s*['"]([^'"]+)['"]"#), false),
        (rx!(r#"setVideoUrlLow\(\s*['"]([^'"]+)['"]"#), false),
        (rx!(r#"setVideoHLS\(\s*['"]([^'"]+)['"]"#), true),
    ] {
        if let Some(raw) = first(pattern, body) {
            return Ok((name, remote(link, raw, hls)?));
        }
    }
    if let Some(raw) = first(rx!(r"flv_url=([^&]+)&"), body) {
        let decoded = percent_encoding::percent_decode_str(raw)
            .decode_utf8()
            .map_err(|_| Error::Invalid)?;
        return Ok((name, remote(link, &decoded, false)?));
    }
    if rx!(r"private video|premium.only|login.required").is_match(body) {
        return Err(Error::Private);
    }
    Err(Error::Invalid)
}

pub(super) fn image(
    link: &Link,
    mut page: Page,
    session: &mut Session<'_, dyn Api + '_>,
) -> Resolved {
    let wait = page.body.contains("redirect-wait");
    let form = if page.body.contains("imgContinue") || page.body.contains("continue_to_image") {
        Some("imgContinue=Continue+to+image+...+")
    } else if wait {
        Some("cti=1&ref=-&rc=0&bt=0&bw=gecko")
    } else {
        None
    };
    if let Some(form) = form {
        page = session.page(Method::Post(form.into()), &page.url)?;
        validate(&page)?;
        if wait {
            page = session.page(Method::Get, &page.url)?;
            validate(&page)?;
        }
    }
    if page.url.path() == "/noimage.php"
        || rx!(r"Image Removed or Bad Link|This image has been removed").is_match(&page.body)
    {
        return Err(Error::Missing);
    }
    let mut name = link.id.clone();
    if let Some(title) =
        first(rx!(r"<title>([^<]+?) \|"), &page.body).filter(|s| !s.eq_ignore_ascii_case(link.host))
    {
        name = format!("{}_{}", link.id, decode(title).trim());
    }
    if !rx!(r"\.(?:jpe?g|gif|png|webp)$").is_match(&name) {
        name.push_str(".jpg");
    }
    let image_pattern = rx!(
        r#"['"](https://[^/'"]+/(?:upload/)?big/[^'"]+|https://[^/'"]+/(?:uploads/)?images/big[^'"]*)['"]"#
    );
    let fallback = first(image_pattern, &page.body)
        .and_then(|s| Url::parse(&decode(s)).ok())
        .filter(|u| check_media(link.host, u).is_ok());
    let url = link
        .url
        .join(&format!("/dlimg.php?id={}", link.id))
        .map_err(|_| Error::Invalid)?;
    Ok((
        name,
        Source::Remote {
            url,
            fallback,
            hls: false,
        },
    ))
}
