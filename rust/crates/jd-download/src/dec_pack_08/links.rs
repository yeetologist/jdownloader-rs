use super::{
    CookieJar, Entry, Error, HashSet, HeaderMap, HeaderValue, List, Method, Page, Result, Site,
    Web, checked, first, is_container, join, json, on_domain, parse_http_url, read_text, redirect,
    referer_headers, required, routes, rows, rx, title, values,
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD},
};

fn decoded(out: &mut List<'_>, s: &str) -> Result<()> {
    let bytes = [STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD]
        .iter()
        .find_map(|e| e.decode(s).ok())
        .ok_or(Error::Protocol)?;
    let raw = std::str::from_utf8(&bytes).map_err(|_| Error::Protocol)?;
    out.push(Entry::new(
        parse_http_url(raw, None).ok_or(Error::Protocol)?,
    ));
    Ok(())
}
pub(super) fn short(w: &mut Web<'_>, out: &mut List<'_>, site: Site) -> Result<()> {
    let mut u = out.source.clone();
    if site == Site::Spy
        && let Some(s) = first(rx!(r"(aHR0[^/]+)/?$"), u.as_str())
    {
        return decoded(out, s);
    }
    let mut cookies = CookieJar::default();
    let mut seen = HashSet::new();
    for hop in 0..6 {
        w.check()?;
        if !seen.insert(u.clone()) {
            return Err(Error::Protocol);
        }
        let response = w
            .api
            .get(&u, &HeaderMap::new(), cookies.header_for(&u))
            .map_err(|_| Error::Network)?;
        cookies.absorb(&u, response.headers());
        if let Some(next) = redirect(response.status(), response.headers(), &u) {
            let v = next?;
            if site == Site::Leit && routes::kind(&v) == Some(site)
                || site == Site::TapeShort
                    && hop == 0
                    && v.host_str().is_some_and(|h| {
                        on_domain(h, "livemixtapes.com") || on_domain(h, "livemixtap.es")
                    })
            {
                u = v;
                u.set_scheme("https").map_err(|()| Error::Protocol)?;
                continue;
            }
            if site == Site::Short
                && v.host_str().is_some_and(|h| on_domain(h, "jumpshare.com"))
                && !is_container(&v)
                && !v.path().starts_with("/v/")
            {
                return Err(Error::Protocol);
            }
            return out.add(&u, v.as_str());
        }
        match response.status().as_u16() {
            404 | 410 => return Err(Error::NotFound),
            401 => return Err(Error::AccountRequired),
            403 => return Err(Error::Restricted),
            429 => return Err(Error::RateLimited(None)),
            200..=299 => (),
            _ => return Err(Error::Protocol),
        }
        let b = read_text(response)?;
        return match site {
            Site::Spy => decoded(
                out,
                required(
                    rx!(r#"class=["']skipButton["'] href=["']https?://[^/]+/red/([^"']+)"#),
                    &b,
                )?,
            ),
            Site::Leit => out.add(
                &u,
                required(
                    rx!(r#"type\s*=\s*["']text["']\s*placeholder\s*=\s*["'](https?://[^"']+)"#),
                    &b,
                )?,
            ),
            _ => Err(Error::Protocol),
        };
    }
    Err(Error::Protocol)
}
pub(super) fn lez(out: &mut List<'_>) -> Result<()> {
    let name = out
        .source
        .query_pairs()
        .find(|(k, _)| k == "name")
        .ok_or(Error::InvalidUrl)?
        .1;
    let name = rx!(r"\.flv$").replace_all(&name, ".mp4");
    if name.contains(['/', '\\']) {
        return Err(Error::InvalidUrl);
    }
    let mut u = join(out.source, "https://www.lezlezlez.com/vidz/")?;
    u.path_segments_mut()
        .map_err(|()| Error::Protocol)?
        .pop_if_empty()
        .push(&name);
    out.push(Entry::new(u).with_name(Some(name.into_owned())));
    Ok(())
}
pub(super) fn keep(w: &mut Web<'_>, out: &mut List<'_>, mut p: Page) -> Result<()> {
    let timer =
        values(rx!(r"(<form\b[^>]*>.*?</form>)"), &p.body).find(|s| s.contains("timer-form"));
    if let Some(form) = timer {
        let mut fields = url::form_urlencoded::Serializer::new(String::new());
        for input in values(rx!(r"(<input\b[^>]+>)"), form) {
            if let Some(k) = first(rx!(r#"name=["']([^"']+)"#), input) {
                fields.append_pair(
                    k,
                    first(rx!(r#"value=["']([^"']*)"#), input).unwrap_or_default(),
                );
            }
        }
        let action = first(rx!(r#"action=["']([^"']+)"#), form).unwrap_or(p.url.as_str());
        let mut target = join(&p.url, action)?;
        if target.origin() != p.url.origin() {
            return Err(Error::Restricted);
        }
        let method = if rx!(r#"method=["']post"#).is_match(form) {
            Method::Post(fields.finish())
        } else {
            target.set_query(Some(&fields.finish()));
            Method::Get
        };
        p = checked(w.page(method, &target)?)?;
    }
    out.title = title(&p.body)
        .map(|s| {
            s.trim_end_matches(" - KeepShield")
                .replace("Protected Links", "")
                .trim()
                .to_owned()
        })
        .filter(|s| !s.is_empty());
    if let Some(raw) = first(rx!(r"var\s+allLinks\s*=\s*(\[.*?\])\s*;"), &p.body) {
        for v in rows(&json(raw)?) {
            out.add(&p.url, v.as_str().ok_or(Error::Protocol)?)?;
        }
    } else {
        for u in values(rx!(r#"data-check-url=["'](https?://[^"']+)"#), &p.body) {
            out.add(&p.url, u)?;
        }
    }
    Ok(())
}
pub(super) fn lock(w: &mut Web<'_>, out: &mut List<'_>, p: &Page) -> Result<()> {
    if routes::kind(&p.url) != Some(Site::Lock) {
        return Err(Error::NotFound);
    }
    let mut headers = referer_headers(&p.url);
    headers.insert("origin", HeaderValue::from_static("https://lockmy.link"));
    let endpoint = join(&p.url, "/api/ajax.php")?;
    for i in 0..out.options.max_pages {
        if i > 0 {
            w.pause(1)?;
        }
        let post = Method::Post(format!("url=[\"{}\"]", out.source));
        let body = checked(w.page_with_headers(post, &endpoint, &headers)?)?.body;
        if rx!(r"^\d+$").is_match(body.trim()) {
            continue;
        }
        let text = serde_json::from_str::<String>(&body)
            .unwrap_or_else(|_| body.replace("\\/", "/").replace("\\\"", "\""));
        if text.contains("not_found") {
            return Err(Error::NotFound);
        }
        for u in values(
            rx!(r#"target=["']_blank["']\s+href=["'](https?://[^"']+)"#),
            &text,
        ) {
            out.add(&p.url, u)?;
        }
        if out.items.is_empty() && text.contains("data:image/png;base64,") {
            return Err(Error::CaptchaRequired);
        }
        return Ok(());
    }
    Err(Error::RateLimited(None))
}
