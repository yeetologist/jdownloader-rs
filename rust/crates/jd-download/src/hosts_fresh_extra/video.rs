use super::{
    Error, HeaderMap, HeaderValue, Item, Link, Method, Url, Value, Web, decode, first, header,
    hostweb, rx, validate,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::fmt::Write as _;

pub(super) fn pbs(link: &mut Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    web.seed_domain("player.pbs.org", "pbsol.station", "WMPN");
    let mut title = None;
    if !rx!(r"^/[a-z]+/[0-9]+/?$").is_match(link.url.path())
        || (link.url.host_str() != Some("player.pbs.org")
            && !link.url.path().starts_with("/video/"))
    {
        let page = web.page(Method::Get, &link.url)?;
        validate(&page)?;
        let b = page.body.replace("\\\"", "\"").replace("\\/", "/");
        first(rx!(r#"(?:mediaid:\s*['"]|startVideo\(['"]|id=["']video-|viralplayer.?/|wnetvid_videoid["']>|data-mediaid=["'])([0-9]+)"#),&b).ok_or(Error::Missing)?.clone_into(&mut link.fid);
        title = field(&b, "videoTitle");
        if field(&b, "availability").is_some_and(|v| v != "available") {
            return Err(Error::Missing);
        }
    }
    let url = Url::parse(&format!("https://player.pbs.org/viralplayer/{}", link.fid))
        .map_err(|_| Error::Invalid)?;
    let page = web.page(Method::Get, &url)?;
    validate(&page)?;
    let b = page.body.replace("\\/", "/");
    if rx!(r#"This video is (?:currently )?not available|class="error-message""#).is_match(&b)
        || field(&b, "availability").is_some_and(|s| s != "available")
    {
        return Err(Error::Missing);
    }
    let name = title
        .or_else(|| field(&b, "title"))
        .map_or_else(|| link.fid.clone(), |t| format!("{}_{t}", link.fid));
    let mut item = Item::new(&format!("{name}.mp4"), None);
    if !download {
        return Ok(item);
    }
    if b.contains("This video is unavailable in your area") {
        return Err(Error::Unavailable(10800));
    }
    let mut hls = false;
    for m in rx!(r#"https://urs\.pbs\.org/redirect/[^<>"'\s]+"#)
        .find_iter(&b)
        .take(16)
    {
        web.check()?;
        let start = Url::parse(&decode(m.as_str())).map_err(|_| Error::Invalid)?;
        super::check_media(link.host, &start)?;
        let response = web
            .api
            .get(&start, &HeaderMap::new(), web.cookies().header_for(&start))
            .map_err(|_| Error::Request)?;
        if let Some(s) = crate::retry::response_delay(&response) {
            return Err(Error::Unavailable(s));
        }
        if response.status().as_u16() == 429 {
            return Err(Error::Unavailable(300));
        }
        if let Some(next) = hostweb::redirect(response.status(), response.headers(), &start) {
            let next = next?;
            if rx!(r"\.m3u8$").is_match(next.path()) {
                hls = true;
            } else if rx!(r"\.mp4$").is_match(next.path()) {
                item.media = Some(next);
                return Ok(item);
            }
        }
    }
    Err(if hls {
        Error::Unsupported
    } else {
        Error::Invalid
    })
}

fn field(b: &str, key: &str) -> Option<String> {
    let re = rx!(r#""(videoTitle|title|availability)"\s*:\s*("(?:\\.|[^"\\])*")"#);
    re.captures_iter(b).find_map(|c| {
        if c.get(1)?.as_str() == key {
            serde_json::from_str(c.get(2)?.as_str()).ok()
        } else {
            None
        }
    })
}

pub(super) fn myspass(link: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    let page = web.page(Method::Get, &link.url)?;
    validate(&page)?;
    let mut token = None;
    let mut cdn = None;
    let mut seen = std::collections::HashSet::new();
    for script in rx!(r#"["']([^"']+\.js)["']"#)
        .captures_iter(&page.body)
        .filter_map(|c| c.get(1))
        .filter(|m| seen.insert(m.as_str()))
        .take(32)
    {
        let url = page.url.join(script.as_str()).map_err(|_| Error::Invalid)?;
        let js = web.page(Method::Get, &url)?;
        validate(&js)?;
        token =
            token.or_else(|| first(rx!(r"(Bearer [a-f0-9]{256})"), &js.body).map(str::to_owned));
        cdn = cdn.or_else(|| {
            first(
                rx!(r"(?:uri\s*:|d\s*=|contentUrl\s*:)\s*\x60(https://[^/,$\x60]+)"),
                &js.body,
            )
            .map(str::to_owned)
        });
        if token.is_some() && (!download || cdn.is_some()) {
            break;
        }
    }
    let mut headers = HeaderMap::new();
    headers.insert(
        header::AUTHORIZATION,
        HeaderValue::from_str(&token.ok_or(Error::Invalid)?).map_err(|_| Error::Invalid)?,
    );
    let url=Url::parse(&format!("https://cms-myspass.vanilla-ott.com/api/videos/{}?populate[season][fields]=name&populate[format][fields]=name&",link.fid)).map_err(|_|Error::Invalid)?;
    let response = web.get_headers(&url, &headers)?;
    if response.status().as_u16() == 404 {
        return Err(Error::Missing);
    }
    if !response.status().is_success() {
        return Err(Error::Request);
    }
    let data: Value =
        serde_json::from_str(&hostweb::read_text(response)?).map_err(|_| Error::Invalid)?;
    if !data["error"].is_null() {
        return Err(Error::Missing);
    }
    let attr = &data["data"]["attributes"];
    let title =
        rx!(r"\(Folge [0-9]+\)").replace_all(attr["title"].as_str().ok_or(Error::Invalid)?, "");
    let mut name = attr
        .pointer("/format/data/attributes/name")
        .and_then(Value::as_str)
        .unwrap_or_else(|| title.trim())
        .to_owned();
    if let Some(unique) = attr["unique_name"].as_str() {
        let add_title = !name.contains(title.trim());
        if let (Some(s), Some(e)) = (
            first(rx!(r"Staffel ([0-9]+)"), unique),
            first(rx!(r"Folge ([0-9]+)"), unique),
        ) {
            write!(name, " - S{s:0>2}E{e:0>2}").map_err(|_| Error::Invalid)?;
        }
        if add_title {
            name.push_str(" - ");
            name.push_str(title.trim());
        }
    }
    let mut item = Item::new(&format!("{}.mp4", decode(name.trim())), None);
    item.resume = false;
    if download {
        let raw = attr["video_url"].as_str().ok_or(Error::Invalid)?;
        if raw.starts_with('/') {
            item.direct(&format!("{}{raw}", cdn.ok_or(Error::Invalid)?))?;
        } else {
            item.direct(raw)?;
        }
    }
    Ok(item)
}

pub(super) fn embed(link: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    let mut headers = HeaderMap::new();
    if let Some(raw) = first(
        rx!(r"[?&#]forced_referer=([a-z0-9+/=]+)"),
        link.url.as_str(),
    ) {
        let bytes = if raw.len().is_multiple_of(2) && raw.bytes().all(|c| c.is_ascii_hexdigit()) {
            (0..raw.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&raw[i..i + 2], 16))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| Error::Invalid)?
        } else {
            STANDARD.decode(raw).map_err(|_| Error::Invalid)?
        };
        let url = Url::parse(std::str::from_utf8(&bytes).map_err(|_| Error::Invalid)?)
            .map_err(|_| Error::Invalid)?;
        if url.scheme() != "https" || url.password().is_some() || !url.username().is_empty() {
            return Err(Error::Invalid);
        }
        headers.insert(
            header::REFERER,
            HeaderValue::from_str(url.as_str()).map_err(|_| Error::Invalid)?,
        );
    }
    let page = web.page_with_headers(Method::Get, &link.url, &headers)?;
    validate(&page)?;
    if rx!(r"<h1>\s*40[34]\s*</h1>").is_match(&page.body) {
        return Err(Error::Missing);
    }
    if download {
        return Err(if rx!(r"playlist\.(?:m3u8|drm)").is_match(&page.body) {
            Error::Unsupported
        } else {
            Error::Invalid
        });
    }
    Ok(Item::new(&format!("{}.mp4", link.fid), None))
}
