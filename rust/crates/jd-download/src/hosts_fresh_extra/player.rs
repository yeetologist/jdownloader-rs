use super::{
    Error, HeaderMap, HeaderValue, Item, Link, Method, Page, Url, Value, Web, decode, first,
    header, pages, rx, validate,
};
use std::time::{SystemTime, UNIX_EPOCH};

const PLAY: &[u8] = b"789ABCDEFGHJKLNMPQRSTUVWX23456YZabcdefghijkmnopqrstuvwxyz1";
const RESPONSE: &[u8] = b"efghijkmnopqrstuvwxyz1789ABCDEFGHJKLNMPQRSTUVWX23456YZabcd";
const REQUEST: &[u8] = b"JKLNMPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz123456789ABCDEFGH";

pub(super) fn is_site(host: &str) -> bool {
    matches!(
        host,
        "highporn.net" | "tanix.net" | "japanhub.net" | "thatav.net" | "javhub.net"
    )
}

fn convert(input: &str, from: &[u8], to: Option<&[u8]>) -> Result<String, Error> {
    if input.is_empty() || input.len() > 4096 {
        return Err(Error::Invalid);
    }
    let base = to.map_or(256, <[u8]>::len);
    let mut digits = Vec::<usize>::new();
    for ch in input.bytes() {
        let mut carry = from.iter().position(|b| *b == ch).ok_or(Error::Invalid)?;
        for digit in &mut digits {
            carry += *digit * from.len();
            *digit = carry % base;
            carry /= base;
        }
        while carry > 0 {
            digits.push(carry % base);
            carry /= base;
        }
    }
    let bytes = digits
        .into_iter()
        .rev()
        .map(|d| match to {
            Some(alphabet) => alphabet.get(d).copied(),
            None => u8::try_from(d).ok(),
        })
        .collect::<Option<Vec<_>>>()
        .ok_or(Error::Invalid)?;
    String::from_utf8(bytes).map_err(|_| Error::Invalid)
}

pub(super) fn video(
    link: &Link,
    page: &Page,
    web: &mut Web<'_>,
    download: bool,
) -> Result<Item, Error> {
    if page.url.path().contains("/error/video_missing") || !page.url.path().contains(&link.fid) {
        return Err(Error::Missing);
    }
    let b = &page.body;
    let jav = link.host == "javhub.net";
    let mut title = if jav {
        first(rx!(r"<title>\s*Watch Free Jav\s+(.*?)\s+from Javhub"), b).map(decode)
    } else {
        pages::attr(b, r#"meta[property="og:title"]"#, "content")
    }
    .unwrap_or_else(|| link.fid.clone());
    if !jav && let Some(raw) = first(rx!(r#""file":\s*"(https?://[^"]+\.mp4[^"]*)""#), b) {
        let mut item = Item::new(&format!("{title}.mp4"), None);
        item.direct(&decode(raw))?;
        return Ok(item);
    }
    let source = if jav {
        let caps=rx!(r#"<button[^>]*class=["'][^"']*playbtn[^"']*["'][^>]*data-src=["']([^"']+)["'][^>]*>(.*?)</button>"#).captures(b).ok_or(Error::Invalid)?;
        let label = rx!(r"<[^>]+>").replace_all(caps.get(2).ok_or(Error::Invalid)?.as_str(), " ");
        if !label.trim().is_empty() {
            title.push('_');
            title.push_str(&decode(label.trim()));
        }
        caps.get(1).ok_or(Error::Invalid)?.as_str()
    } else {
        title.push_str("_1");
        first(rx!(r#"data-src\s*=\s*["']([^"']+)"#), b).ok_or(Error::Invalid)?
    };
    let mut item = Item::new(&format!("{title}.mp4"), None);
    if !download {
        return Ok(item);
    }
    if !jav && source.starts_with("http") {
        item.direct(&decode(source))?;
        return Ok(item);
    }
    let mut headers = HeaderMap::new();
    headers.insert(
        header::REFERER,
        HeaderValue::from_str(page.url.as_str()).map_err(|_| Error::Invalid)?,
    );
    let raw = if jav {
        headers.insert(
            "x-requested-with",
            HeaderValue::from_static("XMLHttpRequest"),
        );
        let data = convert(source, RESPONSE, Some(REQUEST))?;
        let target = link.url.join("/playapi").map_err(|_| Error::Invalid)?;
        let result =
            web.page_with_headers(Method::Post(format!("data={data}")), &target, &headers)?;
        validate(&result)?;
        let json: Value = serde_json::from_str(&result.body).map_err(|_| Error::Invalid)?;
        convert(
            json["playurl"].as_str().ok_or(Error::Unavailable(300))?,
            RESPONSE,
            None,
        )?
    } else {
        play(web, link, source, &mut headers)?
    };
    item.direct(&raw)?;
    Ok(item)
}

fn play(
    web: &mut Web<'_>,
    link: &Link,
    source: &str,
    headers: &mut HeaderMap,
) -> Result<String, Error> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error::Invalid)?
        .as_secs();
    let url = Url::parse(&format!("https://play.openhub.tv/playurl?random={now}"))
        .map_err(|_| Error::Invalid)?;
    let body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("v", source)
        .finish();
    let page = web.page_with_headers(Method::Post(format!("{body}&s=highporn")), &url, headers)?;
    validate(&page)?;
    if let Ok(raw) = convert(page.body.trim(), PLAY, None) {
        return Ok(raw);
    }
    headers.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    let target = link.url.join("/play.php").map_err(|_| Error::Invalid)?;
    let fallback = web.page_with_headers(Method::Post(body), &target, headers)?;
    validate(&fallback)?;
    if fallback.body.trim().eq_ignore_ascii_case("fail") {
        return Err(Error::Unavailable(600));
    }
    Ok(fallback.body.trim().to_owned())
}
