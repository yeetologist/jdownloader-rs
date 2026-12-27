use super::{
    Entry, Error, Result, State, Url, absolute, aes, b64, decode, decoded, extract_plaintext_urls,
    field, first, join, json, rx, site_host,
};
use jd_form::{DocumentParser, FormPart, ParsedForm, form_data};
use std::time::Duration;

pub(super) fn cnl(s: &mut State<'_>, url: &Url) -> Result<()> {
    let path = url
        .path()
        .strip_prefix(if url.scheme() == "cnl" { "/" } else { "/cnl/" })
        .and_then(|v| v.strip_suffix('/'))
        .ok_or(Error::InvalidUrl)?;
    let params = decoded(&percent_encoding::percent_decode_str(path).decode_utf8_lossy())?;
    let mut script = None;
    let mut data = None;
    for line in params.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.eq_ignore_ascii_case("jk") {
            script = Some(decoded(value)?);
        }
        if key.eq_ignore_ascii_case("crypted") {
            data = Some(b64(&decoded(value)?)?);
        }
    }
    let script = script.ok_or(Error::Protocol)?;
    let literal = rx!(
        r#"^\s*function\s+f\s*\(\s*\)\s*\{\s*return\s*["']([a-f0-9]{32})["']\s*;?\s*\}\s*;?\s*$"#
    );
    let hex = first(literal, &script).ok_or(Error::Unsupported)?;
    let mut key = [0u8; 16];
    for (byte, chunk) in key.iter_mut().zip(hex.as_bytes().as_chunks::<2>().0) {
        *byte = u8::from_str_radix(std::str::from_utf8(chunk).map_err(|_| Error::Protocol)?, 16)
            .map_err(|_| Error::Protocol)?;
    }
    let mut data = data.ok_or(Error::Protocol)?;
    aes::decrypt(&key, &mut data, Some(key))?;
    let body = String::from_utf8(data).map_err(|_| Error::Protocol)?;
    for link in extract_plaintext_urls(&decode(body.trim_matches(|c| c <= ' ')), None) {
        s.push(Entry::new(link));
        if s.full() {
            break;
        }
    }
    Ok(())
}

pub(super) fn extract(s: &mut State<'_>, url: &Url, b: &str) -> Result<()> {
    match s.site {
        "container.cool" => container(s, url, b),
        "clicka.cc" => Err(Error::NotFound),
        "clictune.com" => s.add(
            first(rx!(r#"redirect/\?url=(http[^"']+)"#), b).ok_or(Error::Protocol)?,
            None,
        ),
        "catcut.net" => catcut(s, url, b),
        "bluemediafiles.com" => blue(s, url, b),
        "ponselharian.com" => session(s, url, b),
        "btcut.io" => btcut(s, url, b),
        _ => Err(Error::Unsupported),
    }
}

fn forms(b: &str) -> Result<Vec<ParsedForm>> {
    DocumentParser::new()
        .map_err(|_| Error::Protocol)?
        .forms(b)
        .map_err(|_| Error::Protocol)
}
fn fields(form: &ParsedForm) -> String {
    form_data(&form.fields, None)
        .into_iter()
        .filter_map(|part| {
            let FormPart::Variable { key, value } = part else {
                return None;
            };
            Some(format!("{key}={}", value.as_deref().map_or("", |v| v)))
        })
        .collect::<Vec<_>>()
        .join("&")
}
fn container(s: &mut State<'_>, url: &Url, b: &str) -> Result<()> {
    for form in forms(b)? {
        let data = fields(&form);
        let mut params = url::form_urlencoded::parse(data.as_bytes());
        if !params.clone().any(|(k, v)| k == "op" && v == "download1") {
            continue;
        }
        let (_, id) = params
            .find(|(k, v)| k == "id" && rx!(r"(?-i)^[a-z0-9]{12}$").is_match(v))
            .ok_or(Error::NotFound)?;
        let action = join(
            url,
            form.action
                .as_deref()
                .filter(|v| !v.is_empty())
                .map_or(url.as_str(), |v| v),
        )?;
        s.push(Entry::new(join(&action, &format!("/{id}"))?));
        return Ok(());
    }
    Err(Error::NotFound)
}

fn submit(s: &mut State<'_>, url: &Url, form: &ParsedForm) -> Result<String> {
    let mut action = if let Some(raw) = form.action.as_deref().filter(|v| !v.is_empty()) {
        join(url, raw)?
    } else {
        url.clone()
    };
    if action.origin() != url.origin() {
        return Err(Error::Restricted);
    }
    let data = fields(form);
    if form.method == jd_form::method::Method::Get {
        action.set_query(Some(&data));
        s.get(action)
    } else {
        s.post(action, data)
    }
}

fn blue(s: &mut State<'_>, url: &Url, b: &str) -> Result<()> {
    let raw = first(rx!(r#"Goroi_n_Create_Button\s*\(["']([^"']+)"#), b).ok_or(Error::Protocol)?;
    if !raw.is_ascii() || !raw.len().is_multiple_of(2) {
        return Err(Error::Protocol);
    }
    let mid = raw.len() / 2;
    let key: String = raw[..mid.saturating_sub(4)]
        .chars()
        .rev()
        .step_by(2)
        .chain(raw.chars().skip(mid + 4).step_by(2))
        .collect();
    let mut endpoint = join(url, "/get-url.php")?;
    endpoint.query_pairs_mut().append_pair("url", &key);
    if s.fetch(endpoint, None)?.is_some() {
        return Err(Error::Protocol);
    }
    Ok(())
}

fn catcut(s: &mut State<'_>, url: &Url, b: &str) -> Result<()> {
    let pattern = rx!(r#"Base64\.decode\(["']([^"']+)["']\)"#);
    let page;
    let body = if let Some(enc) = first(pattern, b) {
        let one = decoded(enc)?;
        let path = decoded(first(pattern, &one).ok_or(Error::Protocol)?)?;
        let Some((_, html)) = s.fetch(join(url, &path)?, None)? else {
            return Ok(());
        };
        page = html;
        &page
    } else {
        b
    };
    if let Some(link) = first(
        rx!(r#"id\s*=\s*["']noCaptchaBlock["'][^>]*>\s*<a href\s*=\s*["'](http[^"']+)"#),
        body,
    ) {
        return s.add(link, None);
    }
    let raw = first(
        rx!(r#"go_url\s*=\s*decodeURIComponent\(["']([^"']+)"#),
        body,
    )
    .ok_or(Error::Protocol)?;
    let mut link = percent_encoding::percent_decode_str(raw)
        .decode_utf8_lossy()
        .into_owned();
    if link.contains("&amp;")
        && let Some(a) = first(rx!(r"[?&]a=([a-z0-9_/+=%-]+)"), &link)
    {
        link = decoded(a)?;
    }
    if link.contains("away3.php") {
        return Err(Error::CaptchaRequired);
    }
    s.add(&link, None)
}

fn session(s: &mut State<'_>, url: &Url, b: &str) -> Result<()> {
    if site_host(url) != Some(s.site) {
        return Err(Error::NotFound);
    }
    if let Some(form) = forms(b)?
        .iter()
        .find(|f| f.properties.get("id").is_some_and(|id| id == "form"))
    {
        submit(s, url, form)?;
    }
    let endpoint = join(url, "/api/v1/session")?;
    let initial = json(&s.post(endpoint.clone(), String::new())?)?;
    if initial["step"].is_null() {
        return Err(Error::Protocol);
    }
    let verified = json(&s.post(join(url, "/api/v1/verify")?, r#"{"_a":true}"#.to_owned())?)?;
    if !field(&verified, "message")?.eq_ignore_ascii_case("ok") {
        return Err(Error::Protocol);
    }
    json(&s.post(endpoint, String::new())?)?;
    let mut random = [0u8; 3];
    getrandom::fill(&mut random).map_err(|_| Error::Io)?;
    let [key, w, h] = random.map(|n| n % 200);
    let args = serde_json::json!({"key":key,"size":format!("{w}.{h}")});
    let result = json(&s.post(join(url, "/api/v1/go")?, args.to_string())?)?;
    let mut link = absolute(field(&result, "url")?)?;
    let encoded = link
        .query_pairs()
        .find(|(k, v)| k == "u" && v.starts_with("aHR"))
        .map(|(_, v)| v.into_owned());
    if let Some(v) = encoded {
        link = absolute(&decoded(&v.replace(' ', "+"))?)?;
    }
    if link.path() == "/ready/go" {
        let body = s.get(link)?;
        let raw = first(rx!(r#"window\.location\.href\s*=\s*"([^"]+)""#), &body)
            .ok_or(Error::Protocol)?;
        link = absolute(&raw.replace("\\/", "/"))?;
    }
    s.push(Entry::new(link));
    Ok(())
}

fn btcut(s: &mut State<'_>, url: &Url, b: &str) -> Result<()> {
    let mut current = url.clone();
    let mut body = b.to_owned();
    let extra = first(rx!(r#"var url8j\s*=\s*"([^"]+)""#), b);
    for _ in 0..10 {
        if let Some(form) = forms(&body)?
            .iter()
            .find(|f| f.properties.get("id").is_some_and(|id| id == "go-link"))
        {
            if let Some(timer) = first(rx!(r#"class="timer"[^>]*>\s*(\d+)"#), &body) {
                let seconds = timer.parse::<u64>().map_err(|_| Error::Protocol)?;
                if seconds > 120 {
                    return Err(Error::RateLimited(Some(Duration::from_secs(seconds))));
                }
                for _ in 0..seconds {
                    s.check()?;
                    s.api.pause(Duration::from_secs(1));
                }
            }
            let result = json(&submit(s, &current, form)?)?;
            return s.add(field(&result, "url")?, None);
        }
        if let Some(validator) = first(rx!(r#"el\.name\s*=\s*"(validator\d+)""#), &body) {
            body = s.post(
                current.clone(),
                format!("no-recaptcha-noresponse=true&{validator}=true"),
            )?;
            continue;
        }
        let pattern = rx!(
            r#"(?:\d+;url=|(?:var redirectUrl|window\.location\.href)\s*=\s*["'])(https?://[^"']+)"#
        );
        let raw = first(pattern, &body).ok_or(Error::Protocol)?;
        let mut next = join(&current, raw)?;
        if let Some(param) = extra
            && !raw.contains("url8j=")
            && body.contains("http-equiv")
        {
            next.query_pairs_mut().append_pair("url8j", param);
        }
        let Some((location, page)) = s.fetch(next, None)? else {
            return Ok(());
        };
        current = location;
        body = page;
    }
    Err(Error::Protocol)
}
