use super::{
    Entry, Error, HashSet, List, Method, Result, Url, Value, Web, checked, decode, field, first,
    generic, get, join, json, parse_http_url, read_text, redirect, required, rx, size, values,
};

pub(super) fn single(w: &Web<'_>, u: &Url) -> Result<(Option<Url>, String)> {
    w.check()?;
    if u.scheme() != "https"
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
        || !matches!(
            u.host_str(),
            Some(
                "4players.de"
                    | "www.4players.de"
                    | "gamestar.de"
                    | "www.gamestar.de"
                    | "uploadonall.com"
                    | "www.uploadonall.com"
            )
        )
    {
        return Err(Error::Restricted);
    }
    let headers = match w.last_url() {
        Some(page) if page.origin() == u.origin() => crate::crawl::referer_headers(page),
        Some(_) => return Err(Error::Restricted),
        None => http::HeaderMap::new(),
    };
    let res = w
        .api
        .get(u, &headers, w.cookies().header_for(u))
        .map_err(|_| Error::Network)?;
    if let Some(target) = redirect(res.status(), res.headers(), u) {
        return Ok((
            Some(parse_http_url(target?.as_str(), None).ok_or(Error::Protocol)?),
            String::new(),
        ));
    }
    match res.status().as_u16() {
        404 | 410 => Err(Error::NotFound),
        401 => Err(Error::AccountRequired),
        429 => Err(Error::RateLimited(None)),
        403 => Err(Error::Restricted),
        200..=299 => {
            let b = read_text(res)?;
            if rx!(r#"id=["']captcha(?:Input)?["']|class=["']g-recaptcha"#).is_match(&b) {
                return Err(Error::CaptchaRequired);
            }
            Ok((None, b))
        }
        _ => Err(Error::Protocol),
    }
}

fn status_links(b: &str) -> Result<Vec<String>> {
    if let Ok(Value::Array(data)) = json(b) {
        return Ok(data
            .iter()
            .filter(|v| {
                v["status"].as_str().is_some_and(|s| {
                    s.eq_ignore_ascii_case("ok") || s.eq_ignore_ascii_case("checking")
                })
            })
            .filter_map(|v| {
                first(rx!(r#"href\s*=\s*["']?([^"'\s>]+)"#), v["link"].as_str()?).map(decode)
            })
            .collect());
    }
    let mut links: Vec<_> = values(rx!(r"(/(?:rd?|redirect|dl|mirror)/[0-9a-z]+/[a-z0-9]+)"), b)
        .map(decode)
        .collect();
    if links.is_empty() {
        links.extend(values(rx!(r#"><a href=["']?([^"'\s>]+)["']?\s*target="#), b).map(decode));
    }
    if links.is_empty()
        && (b.contains("<img src=") || b.contains("<td class=\"host\">"))
        && !b.contains("/images/Upload.gif")
    {
        return Err(Error::Protocol);
    }
    Ok(links)
}

fn retry<T>(w: &mut Web<'_>, mut request: impl FnMut(&mut Web<'_>) -> Result<T>) -> Result<T> {
    for _ in 0..4 {
        match request(w) {
            Err(Error::Network) => {
                w.pause(u64::from(getrandom::u32().map_err(|_| Error::Io)? % 5))?;
            }
            result => return result,
        }
    }
    request(w)
}

pub(super) fn multi(w: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let u = out.source;
    let id = required(rx!(r"(?:/|uid=)([a-z0-9]{8})$"), u.as_str())?;
    let status = join(u, &format!("/status.php?uid={id}"))?;
    let p = retry(w, |w| get(w, &status))?;
    let mut seen = HashSet::new();
    for raw in status_links(&p.body)?
        .into_iter()
        .filter(|s| seen.insert(s.clone()))
        .take(out.options.max_pages)
    {
        if rx!(r"^/(?:redirect|rd?|dl|mirror)/").is_match(&raw) {
            let (location, b) = match retry(w, |w| single(w, &join(&p.url, &raw)?)) {
                Err(Error::NotFound) => continue,
                other => other?,
            };
            if let Some(target) = location {
                out.push(Entry::new(target));
            } else if let Some(src) =
                first(rx!(r#"<frame name=["']main["']\s+src=["']([^"']+)"#), &b)
            {
                out.add(&p.url, src)?;
            } else if !b.contains("Error link not available") {
                return Err(Error::Protocol);
            }
        } else if let Some(link) = parse_http_url(&raw, None) {
            out.push(Entry::new(link));
        }
        if out.full() {
            break;
        }
    }
    if out.items.is_empty() {
        return Err(Error::NotFound);
    }
    Ok(())
}

fn gay_link(out: &mut List<'_>, payload: &str) -> Result<()> {
    let text = generic::layer(payload)?;
    let raw = required(rx!(r"download\.php\?id=([a-z0-9_-]+)$"), &text)?;
    let id = if text.contains("sptth") {
        raw.to_owned()
    } else {
        if raw.len() <= 5 {
            return Err(Error::Protocol);
        }
        raw[..5].chars().rev().chain(raw[5..].chars()).collect()
    };
    out.add(
        out.source,
        &format!("https://filesmonster.com/download.php?id={id}"),
    )
}

pub(super) fn redirects(w: &mut Web<'_>, out: &mut List<'_>, site: &str) -> Result<()> {
    let u = out.source;
    if site == "gayfilesmonster.com"
        && let Some(payload) = u.query().and_then(|s| s.strip_prefix("file="))
    {
        return gay_link(out, payload);
    }
    let mut p = get(w, u)?;
    match site {
        "firsturl.de" => {
            if let Some(moved) = first(
                rx!(r#"The document has moved <a href=["']([^"']+)"#),
                &p.body,
            ) {
                p = get(w, &join(&p.url, moved)?)?;
            }
            if p.url.path().ends_with("/not_exists.html") {
                return Err(Error::NotFound);
            }
            let url = first(rx!(r#"location\.href\s*=\s*["']([^"']+)"#), &p.body)
                .ok_or(Error::RateLimited(None))?;
            out.add(&p.url, url)
        }
        "gayfilesmonster.com" => {
            if !p.url.path().contains("/video/") {
                return Err(Error::NotFound);
            }
            for payload in values(
                rx!(r#"["']https?://gayfilesmonster\.com/go\.php\?file=([a-z0-9_/+=%-]+)["']"#),
                &p.body,
            ) {
                gay_link(out, payload)?;
                if out.full() {
                    return Ok(());
                }
            }
            out.links(&p, rx!(r#"<iframe[^<>]*?src=["'](https?://[^"']+)"#))
        }
        _ => {
            let key = required(rx!(r#"["']key["']\s*,\s*["']([a-f0-9]+)"#), &p.body)?;
            let mut token = p.url;
            token.query_pairs_mut().append_pair("token", key);
            let links = get(w, &token)?;
            out.links(
                &links,
                rx!(r#"id=["']gdlink["'][^<]*?href=["'](https?://[^"']+)"#),
            )?;
            if out.items.is_empty() {
                return Err(Error::Protocol);
            }
            Ok(())
        }
    }
}

pub(super) fn monster(w: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let u = out.source;
    let id = required(rx!(r"(?:\?id=|/dl/)([\w-]+)"), u.as_str())?;
    let premium = join(u, &format!("https://filesmonster.com/download.php?id={id}"))?;
    let referer = u
        .query_pairs()
        .find(|(k, _)| k == "wbst")
        .and_then(|(_, s)| parse_http_url(&s, None));
    w.seed_domain("filesmonster.com", "yab_ulanguage", "en");
    let page = get(w, u)?;
    let b = &page.body;
    if rx!(r">File was deleted by owner|>File not found<|>The link could not be decoded<|can be accessed at the").is_match(b){return Err(Error::NotFound)}
    let name = first(
        rx!(r#"(?:class=["']filename["']>|File\s*name\s*:\s*</td>\s*<td[^>]*>)\s*([^<]+)"#),
        b,
    )
    .map(decode);
    let bytes = first(
        rx!(r#"(?:class=["']size["']>|File\s*size\s*:\s*</td>\s*<td[^>]*>)\s*([^<]+)"#),
        b,
    )
    .and_then(|s| size(s, Some(true)));
    if let Some(path) = first(rx!(r#""[^"]*?(/dl/[^"]+)""#), b) {
        let post = checked(w.page(Method::Post(String::new()), &join(u, path)?)?)?;
        if let Some(next) = first(rx!(r"'(/dl/rft/[^']+)'"), &post.body) {
            let parts = get(w, &join(&post.url, next)?)?;
            for row in values(rx!(r"(\{[^{}]+\})"), &parts.body) {
                let v = json(row)?;
                let code = field(&v["dlcode"])?;
                let url = join(&premium, &format!("/dl/{id}/free/2/{code}"))?;
                let len = v["size"]
                    .as_u64()
                    .or_else(|| v["size"].as_str()?.parse().ok());
                out.push(
                    Entry::new(url)
                        .with_name(Some(decode(field(&v["name"])?)))
                        .with_size(len)
                        .with_referer(referer.clone()),
                );
                if out.full() {
                    break;
                }
            }
        }
    }
    if !out.items.is_empty() {
        out.title = name.clone().or_else(|| Some(id.to_owned()));
    }
    out.push(Entry::new(premium).with_name(name).with_size(bytes));
    Ok(())
}
