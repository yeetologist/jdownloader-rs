use super::{
    Error, Item, Link, Method, Value, Web, decode, field, first, get, join, json_page, number, rx,
    size, validate, wait, xhr,
};
use scraper::{Html, Selector};
use url::form_urlencoded::Serializer;

fn download_form(html: &str) -> Result<Option<String>, Error> {
    let doc = Html::parse_document(html);
    let selector =
        Selector::parse(r#"form[action="/download/get"]"#).map_err(|_| Error::Invalid)?;
    let Some(form) = doc.select(&selector).next() else {
        return Ok(None);
    };
    let mut params = Serializer::new(String::new());
    for input in form.select(&Selector::parse("input[name]").map_err(|_| Error::Invalid)?) {
        if input.attr("disabled").is_some()
            || matches!(input.attr("type"), Some("submit" | "button" | "file"))
            || matches!(input.attr("type"), Some("checkbox" | "radio"))
                && input.attr("checked").is_none()
        {
            continue;
        }
        if let Some(name) = input.attr("name") {
            params.append_pair(name, input.attr("value").unwrap_or_default());
        }
    }
    Ok(Some(params.finish()))
}

pub(super) fn share(link: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    let base = join(&link.url, "https://www.fshare.vn/site")?;
    get(web, &base)?;
    get(web, &join(&base, "/site/location?lang=vi")?)?;
    let p = get(web, &link.url)?;
    if p.downloadable {
        let mut it = Item::new(&link.id, None);
        it.media = Some(p.url);
        return Ok(it);
    }
    let b = &p.body;
    if rx!(
        r"Error 404|Not Found - Fshare|Liên kết bạn chọn không tồn tại|Liên kết không chính xác|Liên kết bị xóa|Your requested file does not exist|The file has been deleted|/images/Filenotfound"
    ).is_match(b) {
        return Err(Error::Missing);
    }
    let name = first(rx!(r"<title>([^<]+)</title>"), b)
        .or_else(|| first(rx!(r#"id="file-name-r"[^>]*>([^<]+)"#), b))
        .unwrap_or(&link.id);
    let bytes =
        first(rx!(r"(?:>|\|)\s*([0-9.,]+\s*[KMGT]?B)\s*<"), b).and_then(|s| size(s, Some(true)));
    let mut it = Item::new(
        &decode(
            name.trim_start_matches("Fshare - ")
                .trim_end_matches(" - Fshare"),
        ),
        bytes,
    );
    it.resume = false;
    if !download {
        return Ok(it);
    }
    if b.contains("password-form") {
        return Err(Error::Password);
    }
    if b.contains("Tài khoản của bạn thuộc GUEST nên chỉ tải xuống") {
        return Err(Error::RateLimited(7200));
    }
    let mut data = Value::Null;
    if let Some(body) = download_form(b)? {
        let action = join(&p.url, "/download/get")?;
        for attempt in 0..2 {
            let r =
                validate(web.page_with_headers(Method::Post(body.clone()), &action, &xhr())?)?;
            if rx!(r"Too many download sessions|Quá nhiều phiên tải").is_match(&r.body) {
                if attempt == 1 {
                    return Err(Error::RateLimited(180));
                }
                wait(web, 10)?;
                continue;
            }
            data = serde_json::from_str(&r.body).unwrap_or(Value::Null);
            break;
        }
        if data["policydowload"] == true {
            return Err(Error::Account);
        }
        if data.get("errors").is_some() {
            return Err(Error::Unavailable(180));
        }
        if data["msg"]
            .as_str()
            .is_some_and(|m| m.contains("Server error"))
        {
            return Err(Error::Unavailable(300));
        }
    }
    let raw = data["url"]
        .as_str()
        .or_else(|| first(rx!(r#"window\.location\s*=\s*['"]([^'"]+)"#), b))
        .or_else(|| {
            first(
                rx!(r#"<form action="(https://download[^.]+\.fshare\.vn/download/[^"]+)""#),
                b,
            )
        })
        .ok_or(Error::Invalid)?;
    it.direct(&p.url, raw)?;
    let seconds = number(&data["wait_time"])
        .or_else(|| first(rx!(r#"var count\s*=\s*"?([0-9]+)"#), b)?.parse().ok())
        .unwrap_or(35);
    wait(web, seconds)?;
    Ok(it)
}

fn limits(b: &str) -> Result<(), Error> {
    if rx!(
        r"File was deleted by owner|File not found|The link could not be decoded|DL_FileNotFound"
    )
    .is_match(b)
    {
        return Err(Error::Missing);
    }
    if b.contains("You need Premium membership") {
        return Err(Error::Account);
    }
    if b.contains("Download not available at the moment") {
        return Err(Error::Unavailable(7200));
    }
    if let Some(minutes) = first(
        rx!(
            r"(?:start of downloading|is already in use|start new download in|available (?:for (?:free )?download )?in|interval between free downloads is) ([0-9]+)"
        ),
        b,
    ) {
        return Err(Error::RateLimited(
            minutes
                .parse::<u64>()
                .map_err(|_| Error::Invalid)?
                .saturating_mul(60),
        ));
    }
    Ok(())
}

pub(super) fn monster(link: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    web.seed_domain(link.host, "yab_ulanguage", "en");
    let mut p = get(web, &link.url)?;
    if p.url.as_str().contains("DL_FileNotFound") {
        return Err(Error::Missing);
    }
    limits(&p.body)?;
    let name = first(
        rx!(r#"(?:class="filename">|File\s*name\s*:\s*</td>\s*<td[^>]*>)([^<]+)"#),
        &p.body,
    )
    .unwrap_or(&link.id);
    let bytes = first(
        rx!(r#"(?:class="size">|File\s*size\s*:\s*</td>\s*<td[^>]*>)([^<]+)"#),
        &p.body,
    )
    .and_then(|v| size(v, Some(true)));
    let mut it = Item::new(&decode(name), bytes);
    it.resume = false;
    if !download {
        return Ok(it);
    }
    if !p.url.path().contains("/free/2/") {
        let path = first(
            rx!(r#"["'](?:https?://(?:www\.)?filesmonster\.com)?(/dl/[^"']+)"#),
            &p.body,
        )
        .ok_or(Error::Account)?;
        let post = join(&p.url, path)?;
        p = validate(web.page(Method::Post(String::new()), &post)?)?;
        limits(&p.body)?;
        if let Some(ticket) = first(rx!(r#"['"](/dl/rft/[^'"]+)['"]"#), &p.body) {
            let listing = get(web, &join(&p.url, ticket)?)?;
            limits(&listing.body)?;
            let mut rows = rx!(r#"\{[^{}]*"dlcode"[^{}]*\}"#).find_iter(&listing.body);
            let row = rows.next().ok_or(Error::Missing)?;
            if rows.next().is_some() {
                return Err(Error::Unsupported);
            }
            let data: Value = serde_json::from_str(row.as_str()).map_err(|_| Error::Invalid)?;
            it.name = decode(field(&data, "name")?);
            it.size = number(&data["size"]);
            p = get(
                web,
                &join(
                    &post,
                    &format!("/dl/{}/free/2/{}", link.id, field(&data, "dlcode")?),
                )?,
            )?;
        } else if let Some(ticket) = first(rx!(r#"reserve_ticket\('(/dl/[^']+)'"#), &p.body) {
            let data = json_page(web.page(Method::Get, &join(&post, ticket)?)?)?;
            p = get(
                web,
                &join(
                    &post,
                    &format!("/dl/{}/free/2/{}/", link.id, field(&data, "dlcode")?),
                )?,
            )?;
        }
        limits(&p.body)?;
    }
    let next = first(rx!(r#"get_link\(['"](/dl/[^"']+)"#), &p.body).ok_or(Error::Invalid)?;
    let seconds = first(rx!(r#"id=['"]sec['"]>([0-9]+)"#), &p.body)
        .unwrap_or("45")
        .parse::<u64>()
        .map_err(|_| Error::Invalid)?;
    wait(web, seconds.saturating_mul(11).div_ceil(10))?;
    let data = json_page(web.page_with_headers(Method::Get, &join(&p.url, next)?, &xhr())?)?;
    it.direct(&p.url, field(&data, "url")?)?;
    Ok(it)
}
