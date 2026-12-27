use super::{
    Entry, Error, HeaderValue, Page, Url, Web, first, header, helpers::b64, leaf, parse_http_url,
    referer_headers, rx, site_host,
};
use jd_form::{DocumentParser, FormPart, ParsedForm, form_data, method::Method};
use std::{sync::OnceLock, time::Duration};

fn forms(html: &str) -> Result<Vec<ParsedForm>, Error> {
    static PARSER: OnceLock<Option<DocumentParser>> = OnceLock::new();
    PARSER
        .get_or_init(|| DocumentParser::new().ok())
        .as_ref()
        .ok_or(Error::Protocol)?
        .forms(html)
        .map_err(|_| Error::Protocol)
}
fn submit(w: &mut Web<'_>, page: &Page, f: &ParsedForm, follow: bool) -> Result<Page, Error> {
    let mut url = match f.action.as_deref().filter(|v| !v.is_empty()) {
        Some(v) => parse_http_url(v, Some(&page.url)).ok_or(Error::Protocol)?,
        None => page.url.clone(),
    };
    if url.origin() != page.url.origin() || url.scheme() != "https" {
        return Err(Error::Restricted);
    }
    let mut data = url::form_urlencoded::Serializer::new(String::new());
    for part in form_data(&f.fields, None) {
        let FormPart::Variable { key, value } = part else {
            return Err(Error::Unsupported);
        };
        if matches!(key.as_str(), "pass" | "password") {
            if f.method != Method::Post {
                return Err(Error::Restricted);
            }
            data.append_pair(
                &key,
                w.options
                    .password
                    .as_deref()
                    .ok_or(Error::PasswordRequired)?,
            );
        } else {
            let pair = format!("{key}={}", value.as_deref().map_or("", |s| s));
            for (k, v) in url::form_urlencoded::parse(pair.as_bytes()) {
                data.append_pair(&k, &v);
            }
        }
    }
    let mut headers = referer_headers(&page.url);
    let body = if f.method == Method::Post {
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/x-www-form-urlencoded"),
        );
        Some(data.finish())
    } else {
        url.set_query(Some(&data.finish()));
        None
    };
    w.request(&url, body, headers, follow)
}

pub(super) fn resolve(w: &mut Web<'_>, u: &Url, site: &str) -> Result<(), Error> {
    if site == "cuttty.com"
        && !leaf(u)
            .bytes()
            .any(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    {
        return Err(Error::NotFound);
    }
    let mut page = w.get(u)?;
    if site == "dlcrypt.net" && u.path().starts_with("/gets/") {
        let path = first(rx!(r"(/views/[a-z0-9]+)"), &page.html).ok_or_else(|| {
            if page.html.contains("<form") {
                Error::CaptchaRequired
            } else {
                Error::Protocol
            }
        })?;
        page = w.get(&u.join(path).map_err(|_| Error::Protocol)?)?;
    }
    let mut password = false;
    for step in 0..5 {
        let s = &page.html;
        if rx!(r"Page Not Found|>\s*Lien introuvable|Link Removed or Expaired").is_match(s)
            || s.contains("Inhalt im Usenet gefunden")
        {
            return Err(Error::NotFound);
        }
        if rx!(r"g-recaptcha|cf-turnstile|turnstile-widget|circlecaptcha|simplecaptcha").is_match(s)
            || rx!(r#"Captcha invalide|value=["']captcha["']"#).is_match(s)
        {
            return Err(Error::CaptchaRequired);
        }
        let forms = forms(s)?;
        let protected = forms
            .iter()
            .find(|f| rx!(r#"name=["'](?:pass|password)["']"#).is_match(&f.html));
        if let Some(f) = protected {
            if password || w.options.password.is_none() {
                return Err(Error::PasswordRequired);
            }
            password = true;
            page = submit(w, &page, f, true)?;
            continue;
        }
        match site {
            "cript.to" => return folder(w, u, &page),
            "dlcrypt.net" => {
                for cap in rx!(r#"<a href="(https?://[^"]+)" target="_blank""#).captures_iter(s) {
                    if let Some(url) = parse_http_url(&cap[1], None)
                        && site_host(&url) != Some(site)
                    {
                        w.add(Entry::new(url));
                    }
                }
                return if w.items.is_empty() {
                    Err(Error::Protocol)
                } else {
                    Ok(())
                };
            }
            "cuttty.com" => return cuty(w, page),
            _ => (),
        }
        let destination = protect_target(s, step);
        if let Some(link) = destination {
            if link.starts_with("aHR") {
                w.add(Entry::new(super::absolute(&b64(link)?)?));
            } else {
                w.link(link, &page.url);
            }
            return Ok(());
        }
        if password {
            return Err(Error::PasswordRequired);
        }
        let f = forms
            .iter()
            .find(|f| {
                f.html.contains("Continuer")
                    || f.html.contains("/telecharger/")
                    || f.html.contains("subform")
            })
            .or_else(|| forms.first())
            .ok_or(Error::Protocol)?;
        if step == 4 {
            return Err(Error::Protocol);
        }
        page = submit(w, &page, f, true)?;
    }
    Err(Error::Protocol)
}

fn folder(w: &mut Web<'_>, u: &Url, page: &Page) -> Result<(), Error> {
    let s = &page.html;
    w.package = Some(
        first(
            rx!(r#"(?:var folder = '|class="col-md-11">\s*<h3>)([^'<]+)"#),
            s,
        )
        .map_or_else(|| leaf(u).to_owned(), super::decode),
    );
    let mut seen = std::collections::HashSet::new();
    for cap in rx!(r#"onclick="popup\('([^']+)'"#).captures_iter(s) {
        let url = parse_http_url(&cap[1], Some(&page.url)).ok_or(Error::Protocol)?;
        if url.origin() != page.url.origin() || !seen.insert(url.clone()) {
            continue;
        }
        let result = w.request(&url, None, referer_headers(&page.url), false)?;
        if let Some(target) = result.location {
            if target
                .host_str()
                .is_some_and(|h| super::on_domain(h, "cript.to"))
            {
                if target.path() == "/bot" {
                    return Err(Error::CaptchaRequired);
                }
            } else if let Some(link) = parse_http_url(target.as_str(), None) {
                w.add(Entry::new(link));
            }
        }
        if w.full() || seen.len() >= w.options.max_pages {
            break;
        }
    }
    if w.items.is_empty() && s.contains("cript.to/dlc/") {
        return Err(Error::Unsupported);
    }
    Ok(())
}
fn cuty(w: &mut Web<'_>, mut page: Page) -> Result<(), Error> {
    let mut final_step = 0;
    for step in 0..4 {
        let s = &page.html;
        if rx!(r"g-recaptcha|cf-turnstile|turnstile-widget").is_match(s) {
            return Err(Error::CaptchaRequired);
        }
        let list = forms(s)?;
        let by_id = |id: &str| {
            list.iter()
                .find(|f| f.properties.get("id").is_some_and(|v| v == id))
        };
        if step < 2
            && final_step == 0
            && let Some(f) = by_id("free-submit-form")
        {
            page = submit(w, &page, f, true)?;
            continue;
        }
        let f = by_id("submit-form")
            .or_else(|| {
                list.iter()
                    .find(|f| f.action.as_ref().is_some_and(|a| a.contains("/go/")))
            })
            .or_else(|| by_id("free-submit-form"))
            .ok_or(Error::Protocol)?;
        if final_step == 1
            && let Some(wait) = first(rx!(r#"class="timer"[^>]*>(\d{1,2})</span>"#), s)
                .and_then(|v| v.parse::<u32>().ok())
        {
            for _ in 0..wait * 4 {
                w.check()?;
                w.api.pause(Duration::from_millis(250));
            }
        }
        page = submit(w, &page, f, false)?;
        if let Some(target) = page.location {
            w.add(Entry::new(super::absolute(target.as_str())?));
            return Ok(());
        }
        final_step += 1;
        if final_step == 2 {
            break;
        }
    }
    Err(Error::Protocol)
}

fn protect_target(s: &str, step: usize) -> Option<&str> {
    let direct = first(
        rx!(r#"go\.php\?url=(https?://[^"<\s]+|aHR[a-z0-9+/=%]+)"#),
        s,
    );
    if step == 0 {
        return direct;
    }
    [
        rx!(r#"class="btn-proceed"[^>]*href="(https?://[^"]+)"#),
        rx!(r#"<a href="(https?://[^"]+)" rel="external nofollow""#),
        rx!(r#"<div class="lienet"><a[^>]*href="([^"]+)"#),
        rx!(r#"class="showURL">\s*([^<]+)"#),
    ]
    .iter()
    .find_map(|re| first(re, s))
    .or(direct)
}
