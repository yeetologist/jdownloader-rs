use super::{
    Error, File, HeaderMap, Link, Method, Value, Web, decode, first, headers, hostweb, network,
    number, parse_url, rx, status, url_name,
};
use scraper::{Html, Selector};

pub(super) fn fichier_errors(code: u16, body: &str) -> Result<(), Error> {
    let wait = rx!(
        r"(?:you must wait(?: at least| up to)?|vous devez attendre encore)\s*([0-9]+)\s*minutes"
    );
    if let Some(minutes) = first(wait, body).and_then(|v| v.parse::<u64>().ok()) {
        return Err(Error::RateLimited(minutes.saturating_mul(60)));
    }
    let checks = [
        (rx!(r">\s*File not found"), Error::Missing),
        (rx!(r#"name\s*=\s*["']?pass(?:["'\s>])"#), Error::Password),
        (
            rx!(r"reserved access to the subscribers|premium (?:only|required)"),
            Error::Premium,
        ),
        (
            rx!(r"not possible to free unregistered users"),
            Error::Account,
        ),
        (
            rx!(
                r"(?:access to )?this file is protected|professional infrastructure detected|usage of professional services is restricted"
            ),
            Error::Refused,
        ),
        (rx!(r"Your requests are too fast"), Error::RateLimited(30)),
        (
            rx!(
                r"IP Locked|Will be unlocked within 1h|The free offer is intended to|Your account will be unlock"
            ),
            Error::RateLimited(3600),
        ),
        (
            rx!(
                r"free downloads are limited|free download is temporarily limited|all free (?:guest|download) slots"
            ),
            Error::Unavailable(900),
        ),
        (
            rx!(
                r"one file at a time|you already downloading|you must wait for another|wait between downloads|please wait a few seconds|téléchargements en cours|veuillez patienter avant"
            ),
            Error::RateLimited(300),
        ),
        (rx!(r"Software error"), Error::Unavailable(600)),
        (
            rx!(r"Can't connect DB|Internal error|Connexion à la base de données impossible"),
            Error::Unavailable(300),
        ),
        (
            rx!(r"Our services are in maintenance"),
            Error::Unavailable(1200),
        ),
    ];
    for (pattern, error) in checks {
        if pattern.is_match(body) {
            return Err(error);
        }
    }
    if code == 403 {
        return Err(Error::Unavailable(900));
    }
    status(code, body)
}
fn form(body: &str) -> Result<(String, String), Error> {
    let doc = Html::parse_document(body);
    let selector = |s: &str| Selector::parse(s).map_err(|_| Error::Invalid);
    let form = doc
        .select(&selector("form")?)
        .next()
        .ok_or(Error::Invalid)?;
    let mut fields = url::form_urlencoded::Serializer::new(String::new());
    for input in form.select(&selector("input[name]:not([disabled])")?) {
        let Some(name) = input.attr("name") else {
            continue;
        };
        if matches!(name, "save" | "did")
            || matches!(input.attr("type"), Some("submit" | "button" | "reset"))
        {
            continue;
        }
        if matches!(input.attr("type"), Some("checkbox" | "radio"))
            && input.attr("checked").is_none()
        {
            continue;
        }
        fields.append_pair(name, input.attr("value").unwrap_or_default());
    }
    fields.append_pair("did", "1");
    Ok((
        form.attr("action").unwrap_or_default().to_owned(),
        fields.finish(),
    ))
}
pub(super) fn fichier(
    session: &mut Web<'_>,
    link: &Link,
    file: &mut File,
    download: bool,
) -> Result<(), Error> {
    session.seed_domain("1fichier.com", "LG", "en");
    let h = headers(&[
        (
            "accept",
            "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
        ),
        ("accept-language", "en-us,en;q=0.5"),
    ])?;
    let encoded =
        url::form_urlencoded::byte_serialize(link.url.as_str().as_bytes()).collect::<String>();
    let check = session.page_with_headers(
        Method::Post(format!("links[]={encoded}")),
        &parse_url("https://1fichier.com/check_links.pl")?,
        &h,
    )?;
    fichier_errors(check.status, &check.body)?;
    let record = check
        .body
        .lines()
        .find(|s| {
            s.split(';')
                .next()
                .is_some_and(|prefix| prefix.ends_with(&link.key))
        })
        .ok_or(Error::Missing)?;
    let fields = record.split(';').collect::<Vec<_>>();
    match fields.as_slice() {
        [_, name, bytes] => {
            file.metadata(Some(name), Some(bytes.parse().map_err(|_| Error::Invalid)?));
        }
        [_, _, _, "NOT FOUND" | "BAD LINK"] => return Err(Error::Missing),
        [_, _, _, "PRIVATE"] => return Err(Error::Refused),
        _ => return Err(Error::Invalid),
    }
    if !download {
        return Ok(());
    }
    session.set_last_url(None);
    let page = session.page(Method::Get, &parse_url(&format!("{}&lg=en", link.url))?)?;
    if page.downloadable {
        file.direct = page.url;
        file.chunks = 3;
        return Ok(());
    }
    fichier_errors(page.status, &page.body)?;
    if super::detection::detect_embedded_captcha(None, &page.body).is_some() {
        return Err(Error::Captcha);
    }
    let (action, body) = form(&page.body)?;
    let post = page.url.join(&action).map_err(|_| Error::Invalid)?;
    if post.origin() != page.url.origin() {
        return Err(Error::Refused);
    }
    let result = session.page_with_headers(Method::Post(body), &post, &h)?;
    if result.downloadable {
        file.direct = result.url;
        return Ok(());
    }
    fichier_errors(result.status, &result.body)?;
    let button = rx!(r#"<a\s+href=["']([^"']+)["'][^>]*>\s*(?:Click here to|Start your) download"#);
    let fallback = rx!(
        r#"align:middle">\s*<a href=["'](https?://[\w-]+\.(?:1fichier|desfichiers)\.com/[^"']+)"#
    );
    let target = first(button, &result.body)
        .or_else(|| first(fallback, &result.body))
        .ok_or(Error::Invalid)?;
    file.referer = Some(result.url.clone());
    file.target(&result.url, &decode(target))
}
pub(super) fn send_errors(body: &str) -> Result<(), Error> {
    if rx!(
        r"the file you requested is not available|The page you are looking for is\s+not available"
    )
    .is_match(body)
    {
        return Err(Error::Missing);
    }
    if body.contains("filepassword") || body.contains("Incorrect Password") {
        return Err(Error::Password);
    }
    if body.contains("You cannot download more than one file at a time") {
        return Err(Error::RateLimited(600));
    }
    if body.contains("You may now download the file") {
        return Err(Error::Unavailable(30));
    }
    if body.contains("full capacity") || body.contains("The file is not currently available") {
        return Err(Error::Unavailable(300));
    }
    if let Some(wait) = rx!(r"again in\s*([0-9]+)h.*?([0-9]+)m").captures(body) {
        let hours = wait[1].parse::<u64>().map_err(|_| Error::Invalid)?;
        let minutes = wait[2].parse::<u64>().map_err(|_| Error::Invalid)?;
        return Err(Error::RateLimited(
            hours
                .saturating_mul(3600)
                .saturating_add(minutes.saturating_mul(60))
                .saturating_add(1),
        ));
    }
    if rx!(
        r"reached (?:your )?daily download|this connection has reached the|300MB hourly download"
    )
    .is_match(body)
    {
        return Err(Error::RateLimited(3600));
    }
    Ok(())
}
pub(super) fn dropbox_errors(code: u16, body: &str) -> Result<(), Error> {
    if body.contains("images/sharing/error_") || body.contains("/images/precaution") {
        return Err(Error::Missing);
    }
    if body.contains("Link Temporarily Disabled") {
        return Err(Error::Unavailable(600));
    }
    if body.contains("password-form") || body.contains("/sm/password") {
        return Err(Error::Password);
    }
    match code {
        400 | 460 => Err(Error::Missing),
        429 => Err(Error::RateLimited(3600)),
        509 => Err(Error::Unavailable(3600)),
        500 => Err(Error::Unavailable(60)),
        _ => status(code, body),
    }
}
pub(super) fn dropbox(session: &mut Web<'_>, link: &Link, file: &mut File) -> Result<(), Error> {
    session.seed_domain("dropbox.com", "locale", "en");
    let mut jar = session.cookies();
    let (url, resp) = file.connect(session.api, &HeaderMap::new(), &mut jar)?;
    file.cookies = jar;
    if url.path().starts_with("/sm/password") {
        return Err(Error::Password);
    }
    if network::downloadable(&resp) {
        file.read_metadata(&resp);
        if file.name().is_none() {
            file.info.name = link.url.path().rsplit('/').next().and_then(url_name);
        }
        return Ok(());
    }
    let code = resp.status().as_u16();
    dropbox_errors(code, &hostweb::read_text(resp)?)?;
    let mut page = link.url.clone();
    page.set_query(None);
    page.query_pairs_mut()
        .extend_pairs(link.url.query_pairs().filter(|(k, _)| k != "dl"))
        .append_pair("dl", "0");
    let result = session.page(Method::Get, &page)?;
    dropbox_errors(result.status, &result.body)?;
    let raw = first(
        rx!(r"InitReact\.mountComponent\(mod,\s*(\{.*?\})\);"),
        &result.body,
    )
    .ok_or(Error::Refused)?;
    let data: Value = serde_json::from_str(raw).map_err(|_| Error::Invalid)?;
    let item = &data["props"]["file"];
    file.metadata(item["filename"].as_str(), number(&item["bytes"]));
    let preview = &item["preview"]["content"];
    let target = preview["full_size_src"]
        .as_str()
        .or_else(|| preview["transcode_url"].as_str())
        .ok_or(Error::Refused)?;
    if target.contains(".m3u8") {
        return Err(Error::Unsupported);
    }
    file.resume = false;
    file.info.size = None;
    file.target(&page, target)
}
