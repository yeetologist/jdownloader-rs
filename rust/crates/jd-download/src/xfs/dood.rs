use super::{Error, Info, Link, UrlKind, page};
use crate::hostweb::{
    self, Api, Method, Page, Session,
    text::{decode, rx},
};
use http::{HeaderMap, HeaderValue, header};
use reqwest::Url;
use std::time::{SystemTime, UNIX_EPOCH};

fn looks_supported(url: &Url) -> bool {
    rx!(r"(?i)^/(?:d|e)/[a-z0-9]+$").is_match(url.path())
}

fn is_challenge(page: &Page) -> bool {
    let body = &page.body;
    if matches!(page.status, 403 | 503)
        && rx!(r"(?i)challenge-platform|cf-chl|cf-browser-verification|Just a moment\.\.\.|cf-turnstile")
            .is_match(body)
    {
        return true;
    }
    rx!(r#"\$\.get\("(/[^"]+op=validate&gc_response=)"#).is_match(body)
        || (rx!(r"(?i)cf-turnstile").is_match(body) && !body.contains("/pass_md5/"))
}

fn is_offline(link: &Link, page: &Page) -> bool {
    let body = &page.body;
    if page.status == 404 || page.status == 410 || !looks_supported(&page.url) {
        return true;
    }
    if rx!(r#"(?i)<iframe\s+src="/e/""#).is_match(body) {
        return !body.contains("minimalUserResponseInMiliseconds")
            && !rx!(r"'/cptr/.*?'").is_match(body);
    }
    if rx!(r"(?is)<h1>\s*Oops!\s*Sorry\s*</h1>\s*<p>\s*File you are looking for is not found")
        .is_match(body)
        || rx!(r"(?i)<title>\s*Video not found\s*\|\s*DoodStream\s*</title>").is_match(body)
        || rx!(r"(?i)>\s*SSL Inspection\s*<|>\s*Would you like to proceed with this session\?\s*<")
            .is_match(body)
    {
        return true;
    }
    link.kind == UrlKind::EmbedE
        && rx!(r"(?is)<h1>\s*Not Found\s*</h1>\s*<p>\s*video you are looking for is not found")
            .is_match(body)
        && !body.contains("</video>")
}

fn clean_title(raw: &str) -> Option<String> {
    let decoded = decode(raw);
    let mut name = decoded.trim().to_owned();
    name = rx!(r"(?i)\s*-\s*DoodStream(?:\.com)?\s*$")
        .replace(&name, "")
        .trim()
        .to_owned();
    name = rx!(r"(?i)\s*-\s*PoopHD$")
        .replace(&name, "")
        .trim()
        .to_owned();
    if name.is_empty() {
        return None;
    }
    if !name.to_ascii_lowercase().ends_with(".mp4") {
        name.push_str(".mp4");
    }
    Some(name)
}

fn extract_name(body: &str, link: &Link) -> String {
    let found = page::first_owned(
        rx!(
            r#"(?i)<meta\s+(?:name|property)\s*=\s*"og:title"[^>]*content\s*=\s*"([^<>"]+)"\s*/?>"#
        ),
        body,
    )
    .or_else(|| page::first_owned(rx!(r#"videoInfo\s*:\s*\{\s*title\s*:\s*"([^"]+)""#), body))
    .or_else(|| page::first_owned(rx!(r"(?is)<title>\s*([^<>]*?)\s*</title>"), body));
    found
        .as_deref()
        .and_then(clean_title)
        .unwrap_or_else(|| link.fallback_name())
}

fn extract_size(body: &str) -> Option<u64> {
    page::first_owned(
        rx!(r#"(?is)class\s*=\s*"size">.*?</i>\s*([^<>"]+)\s*<"#),
        body,
    )
    .as_deref()
    .and_then(page::parse_size)
}

fn dood_url(link: &Link) -> Result<Url, Error> {
    let prefix = if link.kind == UrlKind::Official {
        "/d/"
    } else {
        "/e/"
    };
    link.at(&format!("{prefix}{}", link.fuid))
        .ok_or(Error::Invalid)
}

pub(super) fn check<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    link: &Link,
) -> Result<Info, Error> {
    let page = session.page(Method::Get, &dood_url(link)?)?;
    if is_offline(link, &page) {
        return Err(Error::Missing);
    }
    if page.status >= 400 && is_challenge(&page) {
        return Err(Error::Captcha);
    }
    if page.status >= 400 {
        page::check_errors(link.site, page.status, page.url.as_str(), &page.body)?;
    }
    let restriction = is_challenge(&page).then_some(Error::Captcha);
    let name = Some(extract_name(&page.body, link));
    let size = (link.kind == UrlKind::Official)
        .then(|| extract_size(&page.body))
        .flatten();
    Ok(Info {
        available: true,
        name,
        size,
        variants: Vec::new(),
        restriction,
    })
}

pub(super) fn resolve<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    link: &Link,
) -> Result<(Url, Option<String>, Option<String>), Error> {
    let mut page = session.page(Method::Get, &dood_url(link)?)?;
    if is_offline(link, &page) {
        return Err(Error::Missing);
    }
    if is_challenge(&page) {
        return Err(Error::Captcha);
    }
    let name = Some(extract_name(&page.body, link));
    if link.kind == UrlKind::Official {
        let embed_path =
            page::first_owned(rx!(r#"(?i)<iframe[^>]*src="(/e/[a-z0-9]+)""#), &page.body)
                .ok_or(Error::Unsupported)?;
        let embed_url = page.url.join(&embed_path).map_err(|_| Error::Invalid)?;
        page = session.page(Method::Get, &embed_url)?;
        if is_offline(link, &page) {
            return Err(Error::Missing);
        }
        if is_challenge(&page) {
            return Err(Error::Captcha);
        }
    }
    let pass_path = page::first_owned(rx!(r"'(/pass_md5/[^<>'\x22]+)'"), &page.body)
        .ok_or(Error::Unsupported)?;
    let token =
        page::first_owned(rx!(r"&token=([a-z0-9]+)"), &page.body).ok_or(Error::Unsupported)?;
    let pass_url = page.url.join(&pass_path).map_err(|_| Error::Invalid)?;
    let mut headers = HeaderMap::new();
    headers.insert(
        header::HeaderName::from_static("x-requested-with"),
        HeaderValue::from_static("XMLHttpRequest"),
    );
    if let Ok(val) = HeaderValue::from_str(page.url.as_str()) {
        headers.insert(header::REFERER, val);
    }
    let pass_resp = session.get_headers(&pass_url, &headers)?;
    if pass_resp.status() != http::StatusCode::OK {
        return Err(Error::Unavailable(300));
    }
    let body = hostweb::read_text(pass_resp)?;
    let trimmed = body.trim();
    if trimmed.is_empty() || trimmed.starts_with('<') {
        return Err(Error::Unavailable(300));
    }
    let base = Url::parse(trimmed).map_err(|_| Error::Invalid)?;
    let expiry = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let sep = if base.query().is_some() { '&' } else { '?' };
    let full = format!("{base}{sep}token={token}&expiry={expiry}");
    let media = Url::parse(&full).map_err(|_| Error::Invalid)?;
    Ok((media, name, Some(page.url.as_str().to_owned())))
}
