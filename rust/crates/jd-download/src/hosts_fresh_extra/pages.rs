use super::{
    Error, HeaderMap, HeaderValue, Item, Link, Method, Page, Url, Value, Web, decode, first,
    header, leaf, player, rx, size, validate,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use scraper::{Html, Selector};
use std::fmt::Write as _;

pub(super) fn read(
    link: &Link,
    input: &Url,
    web: &mut Web<'_>,
    download: bool,
) -> Result<Item, Error> {
    let mut headers = HeaderMap::new();
    if link.host == "hearthis.at" {
        headers.insert(
            header::ACCEPT_LANGUAGE,
            HeaderValue::from_static("en-gb, en;q=0.9"),
        );
    }
    let mut page = web.page_with_headers(Method::Get, &link.url, &headers)?;
    if link.host == "imx.to" && (page.status == 404 || !page.url.path().contains(&link.fid)) {
        if !input.path().contains("/t/") {
            return Err(Error::Missing);
        }
        let mut item = Item::new(&leaf(input)?, None);
        item.resume = false;
        item.direct(
            &input
                .as_str()
                .replacen("/t/", "/i/", 1)
                .replacen("https://x", "https://i", 1)
                .replacen("http://x", "https://i", 1),
        )?;
        return Ok(item);
    }
    if link.host == "heavy-r.com" && page.body.contains("404 - Not Found") {
        page = web.page(Method::Get, &link.url)?;
    }
    validate(&page)?;
    if link.host != "4share.vn" && page.body.contains("g-recaptcha") {
        return Err(Error::Captcha);
    }
    match link.host {
        "chauthanh.info" => anime(&page),
        "heavy-r.com" => heavy(&page.body),
        "forum.xda-developers.com" => xda(&page),
        "4share.vn" => four(link, &page, download),
        "hearthis.at" => hear(link, &page),
        "imx.to" => imx(link, page, web),
        "khinsider.com" => track(&page.body),
        "filedon.co" => filedon(link, &page, web, download),
        "youpic.com" => photo(link, &page),
        h if player::is_site(h) => player::video(link, &page, web, download),
        _ => Err(Error::Invalid),
    }
}

fn anime(page: &Page) -> Result<Item, Error> {
    let b = &page.body;
    let path = page.url.path().to_ascii_lowercase();
    let (name, raw) = if path.starts_with("/animedownload/") {
        if rx!(r"This video does not exist|Removed due to licensed").is_match(b) {
            return Err(Error::Missing);
        }
        (
            first(rx!(r"<title>Downloading file(.*?)- Download Anime"), b).or_else(|| {
                first(
                    rx!(r#"id=["']content_text["']>\s*<p><center><b>(.*?)</b>"#),
                    b,
                )
            }),
            first(rx!(r#"<p>\s*<a href=["'](/[^"']+)"#), b).map(str::to_owned),
        )
    } else if path.starts_with("/animeost/") {
        if !b.contains("[Download to your computer]") {
            return Err(Error::Missing);
        }
        (
            first(rx!(r"File name:\s*<b>([^<]+)"), b),
            first(rx!(r#"["'](/animeOST/download/[^"']+)"#), b).map(str::to_owned),
        )
    } else {
        (
            first(rx!(r">Download file ([^<]+)</h3>"), b),
            first(
                rx!(r#"p100 center middle["']>\s*<a href=["']\.\.(/[^"']+)"#),
                b,
            )
            .map(|s| format!("/anime/download{s}")),
        )
    };
    let mut item = Item::new(&decode(name.ok_or(Error::Missing)?), None);
    item.media = Some(
        page.url
            .join(&decode(&raw.ok_or(Error::Missing)?))
            .map_err(|_| Error::Invalid)?,
    );
    Ok(item)
}

fn heavy(b: &str) -> Result<Item, Error> {
    if b.contains("Video not found!") {
        return Err(Error::Missing);
    }
    let name = first(rx!(r#"id=["']videotitle["']>\s*<h1>([^<]+)"#), b)
        .or_else(|| first(rx!(r"<title>([^<]+)"), b))
        .ok_or(Error::Invalid)?;
    let raw = first(rx!(r#"file:\s*['"](https?://[^'"]+)"#), b)
        .or_else(|| first(rx!(r#"<source\b[^>]*src=["'](https?://[^"']+)"#), b))
        .ok_or(Error::Invalid)?;
    let url = Url::parse(&decode(raw)).map_err(|_| Error::Invalid)?;
    let ext = first(rx!(r"(\.[a-z0-9]{1,4})$"), url.path()).unwrap_or(".mp4");
    let mut item = Item::new(&format!("{}{ext}", decode(name).trim()), None);
    item.media = Some(url);
    Ok(item)
}

fn xda(page: &Page) -> Result<Item, Error> {
    let b = &page.body;
    if rx!(r"This download file is not currently available").is_match(b) {
        return Err(Error::Missing);
    }
    let name = first(rx!(r"Filename\s*:\s*</label>\s*<div>([^<]+)"), b).ok_or(Error::Invalid)?;
    let bytes = first(rx!(r"Size\s*:\s*</label>\s*<div>([^<]+)"), b).and_then(|s| size(s, None));
    let mut item = Item::new(&decode(name), bytes);
    let mut media = page.url.clone();
    media.query_pairs_mut().append_pair("task", "get");
    item.media = Some(media);
    Ok(item)
}

fn four(link: &Link, page: &Page, download: bool) -> Result<Item, Error> {
    let b = &page.body;
    if !page.url.path().ends_with(&link.fid)||rx!(r"FID Không hợp lệ|file not found|file (?:này )?đã (?:bị )?xóa|File không tồn tại|FileLink da bi xoa|file này không còn tồn tại|File suspended:").is_match(b){return Err(Error::Missing)}
    if rx!(r"tạm dừng Download|Thông báo với Administrator|đang bảo dưỡng").is_match(b)
    {
        return Err(Error::Unavailable(1800));
    }
    if download {
        return Err(
            if b.contains("Đăng nhập để tải file này")
                || !rx!(r#"name\s*=\s*["']free_download["']"#).is_match(b)
            {
                Error::Private
            } else {
                Error::Captcha
            },
        );
    }
    let name = first(
        rx!(r"<title>\s*(?:Download|Tải)\s*([^<]+)\s*(?:\||-)\s*4share\.vn"),
        b,
    )
    .or_else(|| first(rx!(r"(?:<h1[^>]*>|Tên File\s*:)\s*<strong>([^<]+)"), b))
    .or_else(|| first(rx!(r#"qqqq1111[^>]*title="([^"]+)""#), b))
    .unwrap_or(&link.fid);
    let bytes=first(rx!(r"(?:(?:Dung lượng|Kích thước)\s*:\s*<(?:b|strong)>|</h1>\s*(?:<strong>)?|</h4>\s*<div>)\s*([^<]+)"),b).and_then(|s|size(s, None));
    Ok(Item::new(&decode(name), bytes))
}

pub(super) fn attr(b: &str, selector: &str, key: &str) -> Option<String> {
    let doc = Html::parse_document(b);
    let sel = Selector::parse(selector).ok()?;
    doc.select(&sel).next()?.attr(key).map(str::to_owned)
}

fn hear(link: &Link, page: &Page) -> Result<Item, Error> {
    if page.url.path().contains("/search/") {
        return Err(Error::Missing);
    }
    let b = &page.body;
    let title = decode(first(rx!(r"<title>\s*([^<|]+)\|"), b).unwrap_or(&link.fid));
    let button = "[data-player-action=download]";
    let label = attr(b, button, "aria-label").unwrap_or_default();
    let bytes = first(rx!(r"\(([^)]+)\)"), &label).and_then(|s| size(s, None));
    let mut item = Item::new(&format!("{}.mp3", title.trim()), bytes);
    let official = attr(b, "[data-player-action=download]:not([data-lock])", "href");
    item.resume = official.is_none();
    let raw = official
        .or_else(|| attr(b, r#"meta[property="og:audio"]"#, "content"))
        .or_else(|| {
            rx!(r#"data-(?:mp3|src)\s*=\s*["'](https?://[^"']+)"#)
                .captures_iter(b)
                .filter_map(|c| c.get(1))
                .find(|m| !m.as_str().contains("/untitled/"))
                .map(|m| decode(m.as_str()))
        });
    if let Some(raw) = raw {
        item.direct(&raw)?;
    } else if attr(b, button, "data-lock").is_some() {
        return Err(Error::Private);
    }
    Ok(item)
}

fn imx(link: &Link, mut page: Page, web: &mut Web<'_>) -> Result<Item, Error> {
    let doc = Html::parse_document(&page.body);
    let forms = Selector::parse("form").map_err(|_| Error::Invalid)?;
    let inputs = Selector::parse("input[name], button[name]").map_err(|_| Error::Invalid)?;
    if let Some(form) = doc.select(&forms).find(|f| {
        f.select(&inputs)
            .any(|i| i.attr("name") == Some("imgContinue"))
    }) {
        let mut action = page
            .url
            .join(form.attr("action").unwrap_or(""))
            .map_err(|_| Error::Invalid)?;
        if action.origin() != page.url.origin() {
            return Err(Error::Invalid);
        }
        let body = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(
                form.select(&inputs)
                    .filter_map(|i| Some((i.attr("name")?, i.attr("value").unwrap_or("")))),
            )
            .finish();
        let method = if form
            .attr("method")
            .is_some_and(|m| m.eq_ignore_ascii_case("get"))
        {
            action.set_query(Some(&body));
            Method::Get
        } else {
            Method::Post(body)
        };
        page = web.page(method, &action)?;
        validate(&page)?;
    }
    let b = &page.body;
    let name = decode(
        first(
            rx!(r#"(?:<title>\s*IMX\.to\s*/|class\s*=\s*["']img-title["'][^>]*>)\s*([^<]+)"#),
            b,
        )
        .unwrap_or(&link.fid),
    );
    let bytes = first(rx!(r"File\s*size\s*<[^>]*>\s*([^<]+)"), b).and_then(|s| size(s, None));
    let mut item = Item::new(&jpg(&name), bytes);
    item.resume = false;
    if let Some(raw) = first(rx!(r#"["'](https?://[^/"']+/u/i/[^"']+)"#), b) {
        item.direct(&decode(raw))?;
    }
    Ok(item)
}

fn jpg(name: &str) -> String {
    format!(
        "{}.jpg",
        rx!(r"\.(?:jpe?g|png|webp|gif)$").replace_all(name.trim(), "")
    )
}

fn photo(link: &Link, page: &Page) -> Result<Item, Error> {
    let b = &page.body;
    let title = attr(b, r#"meta[property="og:title"]"#, "content")
        .or_else(|| first(rx!(r"<title>([^<]+)"), b).map(decode))
        .unwrap_or_else(|| link.fid.clone());
    let title = rx!(r"\s+on YouPic| — YouPic$| by .+$").replace_all(&title, "");
    let mut item = Item::new(&jpg(&title), None);
    let id = super::links::parse(&page.url).map_or_else(|| link.fid.clone(), |l| l.fid);
    if let Some(key) = first(rx!(r#""app"\),\s*"([^"]+)""#), b).and_then(|s| image_key(s, &id)) {
        item.direct(&format!("https://youpic.com/i/{key}001271"))?;
    } else if let Some(raw) = first(rx!(r#"["'](https?://cdn\.[^/"']+/large/[^"']+)"#), b) {
        item.direct(&decode(raw).replacen("/large/", "/huge/", 1))?;
    } else if let Some(path) = first(rx!(r"(/card/message/[0-9]+/[0-9]+)"), b) {
        item.media = Some(page.url.join(path).map_err(|_| Error::Invalid)?);
    }
    Ok(item)
}

fn image_key(encoded: &str, id: &str) -> Option<String> {
    let blob = STANDARD.decode(encoded).ok()?;
    let mut n = id.parse::<u64>().ok()?;
    let mut bytes = Vec::new();
    while n >= 128 {
        bytes.push(u8::try_from(n & 127).ok()? | 128);
        n >>= 7;
    }
    bytes.push(u8::try_from(n).ok()?);
    let start = blob.windows(bytes.len()).position(|w| w == bytes)?;
    let re =
        regex::bytes::Regex::new(r"(?s-u) .{24}\x00{4}.{3}\x00 (.{24}\x00{4}.{3}\x00)").ok()?;
    let key = re.captures(blob.get(start..)?)?.get(1)?.as_bytes();
    let mut hex = String::new();
    for byte in key {
        write!(hex, "{byte:02x}").ok()?;
    }
    Some(hex)
}

fn track(b: &str) -> Result<Item, Error> {
    if rx!(r"due to large server expenses|mass download feature").is_match(b) {
        return Err(Error::Private);
    }
    let mut urls = rx!(r#"["'](https?://[^"']+)["']>\s*<span class=["']songDownloadLink["']"#)
        .captures_iter(b)
        .filter_map(|c| c.get(1));
    let raw = urls.next().ok_or(Error::Invalid)?;
    let url = Url::parse(&decode(raw.as_str())).map_err(|_| Error::Invalid)?;
    let bytes = first(rx!(r"\(([0-9]+\.[0-9]{2} [KMG]B)\)"), b).and_then(|s| size(s, None));
    let mut item = Item::new(&leaf(&url)?, bytes);
    item.media = Some(url);
    Ok(item)
}

fn inertia(b: &str) -> Result<Value, Error> {
    serde_json::from_str(&attr(b, "[data-page]", "data-page").ok_or(Error::Invalid)?)
        .map_err(|_| Error::Invalid)
}

fn filedon(link: &Link, page: &Page, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    let data = inertia(&page.body)?;
    let props = &data["props"];
    match data["component"]
        .as_str()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "public/view" => {}
        "public/view-password" | "public/view-private" => return Err(Error::Private),
        "public/maintenance" => return Err(Error::Unavailable(1800)),
        _ => return Err(Error::Missing),
    }
    let file = props
        .pointer("/sharing/files")
        .filter(|v| !v.is_null())
        .unwrap_or_else(|| &props["files"]);
    let meta = &props["sharing_meta"];
    if !file.is_object()
        || file["status"]
            .as_str()
            .is_some_and(|s| !s.eq_ignore_ascii_case("active"))
        || meta["is_expired"] == true
        || meta["limit_reached"] == true
    {
        return Err(Error::Missing);
    }
    let mut item = Item::new(
        file["name"].as_str().unwrap_or(&link.fid),
        file["size"].as_u64(),
    );
    if !download {
        return Ok(item);
    }
    if meta["allow_download"] == false {
        return Err(Error::Private);
    }
    let (flash, cookies) = download_page(link, page, web)?;
    item.cookies = Some(cookies);
    let props = &flash["props"];
    if let Some(raw) = props["flash"]["download_url"]
        .as_str()
        .filter(|s| !s.is_empty())
    {
        item.direct(raw)?;
    } else if props["flash"]["error"].is_string()
        || props["errors"].as_object().is_some_and(|e| !e.is_empty())
    {
        return Err(Error::Unavailable(300));
    }
    Ok(item)
}

fn download_page(
    link: &Link,
    page: &Page,
    web: &mut Web<'_>,
) -> Result<(Value, super::CookieJar), Error> {
    let csrf = attr(&page.body, "meta[name=csrf-token]", "content").ok_or(Error::Invalid)?;
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    headers.insert(
        "x-csrf-token",
        HeaderValue::from_str(&csrf).map_err(|_| Error::Invalid)?,
    );
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(
        header::ACCEPT,
        HeaderValue::from_static("text/html, application/xhtml+xml"),
    );
    headers.insert(
        header::ORIGIN,
        HeaderValue::from_static("https://filedon.co"),
    );
    let target = link
        .url
        .join(&format!("/download/{}", link.fid))
        .map_err(|_| Error::Invalid)?;
    web.check()?;
    let response = web
        .api
        .post(
            &target,
            &headers,
            "{}".to_owned(),
            web.cookies().header_for(&target),
        )
        .map_err(|_| Error::Request)?;
    if let Some(wait) = crate::retry::response_delay(&response) {
        return Err(Error::Unavailable(wait));
    }
    match response.status().as_u16() {
        429 => return Err(Error::Unavailable(60)),
        419 => return Err(Error::Unavailable(1)),
        200..=399 => {}
        _ => return Err(Error::Request),
    }
    let mut jar = web.cookies();
    jar.absorb(&target, response.headers());
    web.check()?;
    let refreshed = web
        .api
        .get(&link.url, &HeaderMap::new(), jar.header_for(&link.url))
        .map_err(|_| Error::Request)?;
    if let Some(wait) = crate::retry::response_delay(&refreshed) {
        return Err(Error::Unavailable(wait));
    }
    if refreshed.status().as_u16() == 429 {
        return Err(Error::Unavailable(60));
    }
    if !refreshed.status().is_success() {
        return Err(Error::Request);
    }
    jar.absorb(&link.url, refreshed.headers());
    Ok((inertia(&super::hostweb::read_text(refreshed)?)?, jar))
}
