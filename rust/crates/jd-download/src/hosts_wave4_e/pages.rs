use super::{
    Error, HeaderMap, HeaderValue, Item, Link, Method, Page, Url, Web, delay, field, first, get,
    header, join, json, number, rx, validate, web,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use scraper::{Html, Selector};
use url::form_urlencoded::Serializer;
use web::restrictions;

pub(super) fn read(
    link: &Link,
    web: &mut Web<'_>,
    item: &mut Item,
    download: bool,
) -> Result<(), Error> {
    if link.site == "wrzuta.net" && !download {
        let mut api = join(&link.url, "https://api.wrzuta.net/apiJD2/link.php")?;
        api.query_pairs_mut().append_pair("link", link.url.as_str());
        let p = web.page(Method::Get, &api)?;
        if p.status == 403 {
            return Err(Error::NotFound);
        }
        let v = json(&validate(p)?.body)?;
        if !field(&v, "status")?.eq_ignore_ascii_case("ok") {
            return Err(Error::NotFound);
        }
        item.metadata(v["FileName"].as_str(), v["size"].as_str());
        item.info.size = item.info.size.or_else(|| number(&v["size"]));
        return Ok(());
    }
    if matches!(link.site, "upload.city" | "uploadcafe.com") {
        web.seed_domain(link.site, "adb", "0");
    }
    let p = get(web, &link.url)?;
    let b = &p.body;
    if download {
        restrictions(b)?;
    }
    match link.site {
        "filestore.to" => return store(web, item, p, download),
        "9cloud.us" => return nine(web, item, &p, download),
        "windfiles.com" => return wind(web, item, &p, download),
        "wrzuta.net" => {
            if b.contains("Strona nie istnieje") {
                return Err(Error::NotFound);
            }
            if !b.contains("download_file") {
                return Err(Error::AccountRequired);
            }
        }
        "upload.city" => {
            item.metadata(
                first(rx!(r#"class=["']text-break h3["']>([^<]+)"#), b),
                first(rx!(r"<span>\((\d+[^<]+)\)"), b),
            );
            if download {
                let (url, m) = form(&p, "free")?.ok_or(Error::Protocol)?;
                let mut headers = HeaderMap::new();
                headers.insert(
                    header::ORIGIN,
                    HeaderValue::from_static("https://upload.city"),
                );
                let next = validate(web.page_with_headers(m, &url, &headers)?)?;
                restrictions(&next.body)?;
                return Err(Error::Protocol);
            }
        }
        "zerofs.link" => item.metadata(
            first(rx!(r"Name:\s*</b>\s*</span>([^<]+)"), b),
            first(rx!(r"Size:\s*</b>\s*</span>([^<]+)"), b),
        ),
        "uploadcafe.com" => {
            if rx!(r">\s*File Not Found").is_match(b)
                || !rx!(r"const fileId\s*=\s*\d+;").is_match(b)
            {
                return Err(Error::NotFound);
            }
            item.metadata(
                first(rx!(r#"File Name</div>\s*<div[^>]*title=["']([^"']+)"#), b)
                    .or_else(|| first(rx!(r"<title>Uploadcafe - Download ([^<]+)"), b)),
                first(rx!(r"Size</div>\s*<div[^>]*>([^<]+)"), b),
            );
        }
        _ => return Err(Error::InvalidUrl),
    }
    if download {
        return Err(Error::CaptchaRequired);
    }
    Ok(())
}

fn form(p: &Page, goal: &str) -> Result<Option<(Url, Method)>, Error> {
    let html = Html::parse_document(&p.body);
    let forms = Selector::parse("form").map_err(|_| Error::Protocol)?;
    let inputs = Selector::parse("input[name],button[name]").map_err(|_| Error::Protocol)?;
    let buttons = Selector::parse("button").map_err(|_| Error::Protocol)?;
    for f in html.select(&forms) {
        let action = f.attr("action").unwrap_or_default();
        let matched = match goal {
            "free" => f
                .select(&inputs)
                .any(|i| i.attr("name") == Some("method") && i.attr("value") == Some("free")),
            "/download/jump" => action == goal,
            _ => f
                .select(&buttons)
                .any(|b| b.text().collect::<String>().trim() == goal),
        };
        if !matched {
            continue;
        }
        let mut url = if action.is_empty() {
            p.url.clone()
        } else {
            p.url.join(action).map_err(|_| Error::InvalidUrl)?
        };
        if url.origin() != p.url.origin() {
            return Err(Error::InvalidUrl);
        }
        let mut data = Serializer::new(String::new());
        for input in f.select(&inputs) {
            if input.attr("disabled").is_some()
                || matches!(input.attr("type"), Some("checkbox" | "radio"))
                    && input.attr("checked").is_none()
            {
                continue;
            }
            if let Some(name) = input.attr("name") {
                data.append_pair(name, input.attr("value").unwrap_or_default());
            }
        }
        let body = data.finish();
        let method = if f
            .attr("method")
            .is_some_and(|m| m.eq_ignore_ascii_case("post"))
        {
            Method::Post(body)
        } else {
            if !body.is_empty() {
                url.set_query(Some(&body));
            }
            Method::Get
        };
        return Ok(Some((url, method)));
    }
    Ok(None)
}

fn store_errors(p: &Page) -> Result<(), Error> {
    let b = &p.body;
    if rx!(
        r"Datei nicht gefunden|Datei existiert leider nicht mehr|Datei gesperrt|Datei von unseren Servern entfernt|Take Down-Meldung"
    ).is_match(b) {
        return Err(Error::NotFound);
    }
    if b.contains("freien Downloadslots") {
        return Err(delay(600));
    }
    if p.url.path().contains("/error/limit")
        || rx!(r"Datei noch nicht bereit|503 - Service Temporarily Unavailable").is_match(b)
    {
        return Err(delay(300));
    }
    if b.contains("Derzeit haben wir Serverprobleme") {
        return Err(delay(900));
    }
    if b.contains("kein Server zum Download") {
        return Err(delay(600));
    }
    if b.contains("alert-danger page-alert") {
        return Err(Error::Restricted);
    }
    Ok(())
}
fn store(web: &mut Web<'_>, item: &mut Item, mut p: Page, download: bool) -> Result<(), Error> {
    store_errors(&p)?;
    let b = &p.body;
    let filename = rx!(
        r"(?:File:|Filename:?|Dateiname:?)\s*(.*?)\s*(?:Dateigröße|(?:File)?size|Größe):?\s*\d"
    );
    let name = first(rx!(r#"class=["']file["']>\s*([^<]+)"#), b).or_else(|| first(filename, b));
    let bytes = first(rx!(r#"class=["']size["']>\s*(\d+[^<]+)"#), b)
        .or_else(|| first(rx!(r"(\d+(?:[.,]\d+)? [KMG]?B)"), b));
    item.metadata(name, bytes);
    if !download {
        return Ok(());
    }
    for label in ["Download", "Download starten"] {
        if let Some((url, m)) = form(&p, label)? {
            if label == "Download starten" {
                let wait = first(rx!(r#"data-wait=["'](\d+)"#), &p.body)
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(10);
                if wait > 120 {
                    return Err(delay(wait));
                }
                web.pause(wait)?;
            }
            p = validate(web.page(m, &url)?)?;
            store_errors(&p)?;
            restrictions(&p.body)?;
        }
    }
    let raw = first(rx!(r#"<a href\s*=\s*["']([^"']+)["']>hier</a>"#), &p.body)
        .or_else(|| {
            first(
                rx!(r#"<iframe class\s*=\s*["']downframe["'] src\s*=\s*["']([^"']+)"#),
                &p.body,
            )
        })
        .ok_or(Error::Protocol)?;
    item.direct(&p.url, raw)
}
fn nine(web: &mut Web<'_>, item: &mut Item, p: &Page, download: bool) -> Result<(), Error> {
    let b = &p.body;
    item.metadata(
        first(rx!(r">\s*Filename\s*:\s*([^<]+)"), b),
        first(rx!(r">\s*Size\s*:\s*([^<]+)"), b)
            .or_else(|| first(rx!(r"and would make a zip of ([\d.,]+\s*\w+)"), b)),
    );
    if !download {
        return Ok(());
    }
    let next = first(rx!(r#"["'](/download/fetch-buttons/[^"']+)"#), b).ok_or(Error::Protocol)?;
    let page = get(web, &join(&p.url, next)?)?;
    restrictions(&page.body)?;
    item.metadata(
        first(
            rx!(r#"Filename:?\s*</div>\s*<div class=["']value["'][^>]*>([^<]+)"#),
            &page.body,
        ),
        None,
    );
    let raw = first(
        rx!(r#"["'](https?://(?:downloads|slow)\.[^"']+)"#),
        &page.body,
    )
    .or_else(|| {
        first(
            rx!(r#"href=["'](https?://[^"']+)["'][^>]*>\s*Download Slow"#),
            &page.body,
        )
    })
    .ok_or(Error::Protocol)?;
    item.direct(&page.url, raw)
}
fn wind(web: &mut Web<'_>, item: &mut Item, p: &Page, download: bool) -> Result<(), Error> {
    let b = &p.body;
    if rx!(r"分享不存在|Share does not exist").is_match(b) {
        return Err(Error::NotFound);
    }
    let name = first(
        rx!(r#"(?:文件名称|File Name)\s*</th>\s*<th class=["']encn["'][^>]*>([^<]+)"#),
        b,
    );
    item.metadata(
        name,
        first(rx!(r"(?:文件大小|File Size)\s*</th>\s*<th>([^<]+)"), b),
    );
    if let Some(name) = name
        && let Ok(bytes) = STANDARD.decode(name.trim())
        && let Ok(text) = String::from_utf8(bytes)
    {
        item.info.name = String::from_utf16_lossy(
            &text
                .encode_utf16()
                .map(|c| c.wrapping_sub(3))
                .collect::<Vec<_>>(),
        );
    }
    if !download {
        return Ok(());
    }
    let next = first(rx!(r#"["'](/download/slow/[^"']+)"#), b).ok_or(Error::Protocol)?;
    let page = get(web, &join(&p.url, next)?)?;
    restrictions(&page.body)?;
    let (url, m) = form(&page, "/download/jump")?.ok_or(Error::Protocol)?;
    if let Method::Post(body) = m {
        item.post = Some(body);
    }
    item.media = Some(url);
    Ok(())
}
