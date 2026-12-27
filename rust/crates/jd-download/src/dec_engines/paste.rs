use super::{
    Context, Entry, Error, Output, Page, Url, Value, decode, extract_href_urls,
    extract_plaintext_urls, first, rx, safe_component, site_host,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use scraper::{Html, Selector};

const FORM: &str = "application/x-www-form-urlencoded";

pub(super) fn crawl(ctx: &mut Context<'_>, url: &Url, out: &mut Output) -> Result<(), Error> {
    let d = site_host(url).ok_or(Error::InvalidUrl)?;
    let mut page = ctx.get(url)?;
    if let Some(target) = page.target {
        out.items.push(Entry::new(target));
        return Ok(());
    }
    if page.text.contains("NO Existe!") {
        return Err(Error::NotFound);
    }
    if d == "ivpaste.com" {
        let target = url
            .join(&url.path().replacen("/v/", "/p/", 1))
            .map_err(|_| Error::InvalidUrl)?;
        page = ctx.fetch(&target, Some(url), None)?;
    }
    if d == "gpaste.us" && locked(&page.text) {
        let pw = ctx
            .options
            .password
            .as_deref()
            .ok_or(Error::PasswordRequired)?;
        let body = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("password", pw)
            .finish();
        page = ctx.fetch(url, Some(url), Some((FORM, body)))?;
    }
    if d != "pastehill.com" && locked(&page.text) {
        return Err(Error::PasswordRequired);
    }
    let html = Html::parse_document(&page.text);
    let title = select(
        &html,
        ".note_title, .articleFirstTitle, .pastitle, .desc p, .heading, #text h1, h1, h3",
    )
    .or_else(|| select(&html, "title"));
    out.package = title.and_then(|s| safe_component(&decode(&rx!(r"<[^>]+>").replace_all(&s, ""))));
    let text = content(ctx, d, &page, &html)?;
    let text = decode(&text);
    let password = first(
        rx!(r"(?:password|passwort|pass|pw)\s*[:=]\s*([^\s<>]+)"),
        &text,
    )
    .map(str::to_owned);
    let links = extract_plaintext_urls(&text, None)
        .into_iter()
        .chain(extract_href_urls(&text, &page.url));
    out.items.extend(
        links
            .filter(|u| u != url && u != &page.url)
            .map(|u| Entry::new(u).with_password(password.clone())),
    );
    for u in extract_href_urls(&page.text, &page.url) {
        if u.origin() == url.origin()
            && match d {
                "anotepad.com" => u.path().starts_with("/note/download/"),
                "pastehere.xyz" => {
                    u.path() == "/paste.php" && u.query().is_some_and(|q| q.starts_with("download"))
                }
                "pastehill.com" => u.path() == format!("/download{}", url.path()),
                _ => false,
            }
        {
            out.items
                .push(Entry::new(u).with_name(out.package.as_ref().map(|s| format!("{s}.txt"))));
        }
    }
    Ok(())
}
fn locked(html: &str) -> bool {
    rx!(r#"(<input[^>]+type\s*=\s*["']password["']|isPasswordProtected"\s*:\s*true|PostPasswordVerificationForm\[password\])"#).is_match(html)
}
fn select(html: &Html, selector: &str) -> Option<String> {
    let selector = Selector::parse(selector).ok()?;
    Some(html.select(&selector).next()?.inner_html())
}
fn content(ctx: &mut Context<'_>, d: &str, page: &Page, html: &Html) -> Result<String, Error> {
    let url = &page.url;
    if d == "pastehill.com" {
        return hill(ctx, page);
    }
    if d == "spaste.com"
        && rx!(r"^/[sr]/").is_match(url.path())
        && let Some(id) = first(
            rx!(r#"getRedirectLink["'],\s*\{\s*id:\s*['"](\d+)"#),
            &page.text,
        )
    {
        let target = url
            .join("/site/getRedirectLink")
            .map_err(|_| Error::InvalidUrl)?;
        for _ in 0..5 {
            ctx.check()?;
            ctx.api.pause(std::time::Duration::from_secs(1));
        }
        return Ok(ctx
            .fetch(&target, Some(url), Some((FORM, format!("id={id}"))))?
            .text);
    }
    if d == "anotepad.com"
        && let Some(link) = first(
            rx!(r#"href=["'](https?://[^'"]+)["']>\s*Download Link\s*:\s*Click Here"#),
            &page.text,
        )
    {
        return Ok(link.to_owned());
    }
    let selector = match d {
        "anotepad.com" => ".plaintext, .richtext",
        "justpaste.it" | "jpst.it" => "#articleContent",
        "jwpaste.com" | "ivpaste.com" => "pre",
        "lnk.acb.im" => ".base-block",
        "paste2.org" => "ol.highlight.code",
        "pastehere.xyz" => "#p_data",
        "pastebin.com" => "textarea, .source",
        "textup.fr" => "#page-inner",
        "gpaste.us" => ".overthrow.content",
        "pasfox.co" => "#myTabContent",
        "controlc.com" | "tinypaste.com" | "tny.cz" | "pasted.co" | "binbox.io" => ".paste-content",
        "spaste.com" => ".pasteContent",
        "zpaste.net" => "#zPaste-links",
        _ => ".tab_content",
    };
    if let Some(s) = select(html, selector) {
        return Ok(s);
    }
    if rx!(r"g-recaptcha|h-captcha|validateCaptcha|form_captcha|my-captcha-image|captchaSettings")
        .is_match(&page.text)
    {
        return Err(Error::CaptchaRequired);
    }
    if d == "pastebin.com" {
        let raw = format!("/raw{}", url.path());
        if page.text.contains(&raw) {
            return Ok(ctx
                .fetch(
                    &url.join(&raw).map_err(|_| Error::InvalidUrl)?,
                    Some(url),
                    None,
                )?
                .text);
        }
        if url.path().starts_with("/raw/") || !page.text.contains('<') {
            return Ok(page.text.clone());
        }
        return Err(Error::NotFound);
    }
    if selector == ".tab_content" {
        return Ok(page.text.clone());
    }
    Err(Error::Empty)
}

fn hill(ctx: &mut Context<'_>, page: &Page) -> Result<String, Error> {
    let token = first(
        rx!(r#"name=["']csrf-token["']\s+content=["']([^"']+)"#),
        &page.text,
    )
    .ok_or(Error::Protocol)?;
    let mut body = url::form_urlencoded::Serializer::new(String::new());
    body.append_pair("slug", page.url.path().trim_matches('/'))
        .append_pair("_token", token);
    if page.text.contains("unlock_form") {
        body.append_pair(
            "password",
            ctx.options
                .password
                .as_deref()
                .ok_or(Error::PasswordRequired)?,
        );
    }
    let target = page.url.join("/get-paste").map_err(|_| Error::InvalidUrl)?;
    let reply = ctx.fetch(&target, Some(&page.url), Some((FORM, body.finish())))?;
    let data: Value = serde_json::from_str(&reply.text).map_err(|_| Error::Protocol)?;
    if data["status"] == "error" {
        return Err(Error::PasswordRequired);
    }
    let bytes = STANDARD
        .decode(data["content"].as_str().ok_or(Error::Protocol)?)
        .map_err(|_| Error::Protocol)?;
    let text = String::from_utf8(bytes).map_err(|_| Error::Protocol)?;
    Ok(percent_encoding::percent_decode_str(&text)
        .decode_utf8_lossy()
        .into_owned())
}
