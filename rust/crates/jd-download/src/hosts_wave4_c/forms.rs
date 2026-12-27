use super::{
    Error, HeaderMap, HeaderValue, Item, Link, Method, Page, Url, Value, Web, checked, decode,
    delay, field, first, get, header, join, json, rx, size,
};
use scraper::{Html, Selector};
use std::collections::BTreeMap;

pub(super) fn read(l: &Link, p: &Page, w: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    let b = &p.body;
    let zinc = l.site == "zincdrive.com";
    let (name, bytes) = if zinc {
        if rx!(r"<title>\s*Download Folder:").is_match(b) {
            return Err(Error::NotFound);
        }
        (
            first(
                rx!(r"<title>\s*Download File:\s*([^<]+?)\s*—\s*ZincDrive"),
                b,
            )
            .or_else(|| first(rx!(r#""name":\s*'([^']+)'"#), b)),
            first(rx!(r#""contentSize":\s*'([^']+)'"#), b),
        )
    } else {
        (
            first(rx!(r"File name:\s*</b>\s*</span>\s*<span[^>]*>([^<]+)"), b).or_else(|| {
                first(
                    rx!(r#"<h5 class="text-secondary mb-3"[^>]*>\s*(?:About )?([^<]+)"#),
                    b,
                )
            }),
            first(rx!(r"File size:\s*</b>\s*</span>\s*<span[^>]*>([^<]+)"), b),
        )
    };
    let mut out = Item::new(
        decode(name.unwrap_or(&l.fid)),
        bytes.and_then(|s| size(s, None)),
        None,
    );
    if download {
        let result = if zinc {
            zinc_flow(l, p, w, &mut out)?
        } else {
            jio(l, p, w)?
        };
        if let Ok(url) = field(&result["download_link"]) {
            out.media.push(url.into());
        } else if !result["message"].is_null() || !result["error"].is_null() {
            return Err(Error::RateLimited(None));
        }
    }
    Ok(out)
}

fn csrf(p: &Page) -> Result<(&str, HeaderMap), Error> {
    let token = first(
        rx!(r#"name=["']csrf-token["']\s+content=["']([^"']+)"#),
        &p.body,
    )
    .ok_or(Error::Protocol)?;
    let mut h = HeaderMap::new();
    h.insert(
        header::ORIGIN,
        HeaderValue::from_str(&p.url.origin().ascii_serialization())
            .map_err(|_| Error::Protocol)?,
    );
    Ok((token, h))
}

fn submit(
    w: &mut Web<'_>,
    p: &Page,
    id: &str,
    headers: &HeaderMap,
) -> Result<(Page, String), Error> {
    let doc = Html::parse_document(&p.body);
    let forms = Selector::parse("form").map_err(|_| Error::Protocol)?;
    let inputs = Selector::parse("input[name]").map_err(|_| Error::Protocol)?;
    let mut list = doc.select(&forms);
    let f = list
        .find(|f| match id {
            "method" => f.select(&inputs).any(|i| i.attr("name") == Some("method")),
            _ => f.attr("id") == Some(id),
        })
        .or_else(|| {
            (id == "down_2Form" && doc.select(&forms).count() == 1)
                .then(|| doc.select(&forms).next())
                .flatten()
        })
        .ok_or(Error::Protocol)?;
    let mut values = BTreeMap::new();
    for i in f.select(&inputs) {
        if let Some(name) = i.attr("name") {
            values.insert(name, i.attr("value").unwrap_or_default());
        }
    }
    if id == "zdForm" {
        values.insert("blocked", "1");
        values.insert("_token", csrf(p)?.0);
    }
    let mut target = join(&p.url, f.attr("action").unwrap_or(""))?;
    if target.origin() != p.url.origin() {
        return Err(Error::InvalidUrl);
    }
    let dlt = values.get("_dlt").copied().unwrap_or_default().to_owned();
    let data = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(values)
        .finish();
    let method = if f
        .attr("method")
        .is_some_and(|m| m.eq_ignore_ascii_case("get"))
    {
        target.set_query(Some(&data));
        Method::Get
    } else {
        Method::Post(data)
    };
    Ok((
        checked(w.page_with_headers(method, &target, headers)?)?,
        dlt,
    ))
}

fn wait(w: &Web<'_>, p: &Page, default: u64) -> Result<(), Error> {
    let secs = first(rx!(r"Please wait <span[^>]*>([0-9]{1,3})</span>"), &p.body)
        .and_then(|s| s.parse().ok())
        .unwrap_or(default);
    if secs > 120 {
        return Err(delay(secs));
    }
    Ok(w.pause(secs)?)
}

fn generate(
    w: &mut Web<'_>,
    l: &Link,
    mut headers: HeaderMap,
    body: String,
) -> Result<Value, Error> {
    headers.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    let url = join(&l.url, &format!("/{}/file/generate", l.fid))?;
    json(&checked(w.page_with_headers(
        Method::Post(body),
        &url,
        &headers,
    )?)?)
}

fn zinc_flow(l: &Link, p: &Page, w: &mut Web<'_>, out: &mut Item) -> Result<Value, Error> {
    let (token, mut headers) = csrf(p)?;
    submit(w, p, "zdForm", &headers)?;
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    let gateway = join(&p.url, &format!("/{}/gateway/proceed", l.fid))?;
    let v = json(&checked(w.page_with_headers(
        Method::Post(serde_json::json!({"_token":token}).to_string()),
        &gateway,
        &headers,
    )?)?)?;
    let path = format!("/{}/file", l.fid);
    if v["redirect_url"] != path {
        return Err(Error::Protocol);
    }
    let first_page = get(w, &join(&p.url, &path)?)?;
    if let Some(name) = first(
        rx!(r">\s*Download File\s*</span><[^>]*>\s*([^<]+)"),
        &first_page.body,
    )
    .filter(|s| s.trim().len() > out.name.len())
    {
        out.name = decode(name);
    }
    wait(w, &first_page, 10)?;
    let (second, _) = submit(w, &first_page, "down_1Form", &HeaderMap::new())?;
    wait(w, &second, 10)?;
    let (last, dlt) = submit(w, &second, "down_2Form", &HeaderMap::new())?;
    if dlt.is_empty() {
        return Err(Error::Protocol);
    }
    wait(w, &last, 27)?;
    headers.remove(header::CONTENT_TYPE);
    generate(
        w,
        l,
        headers,
        url::form_urlencoded::Serializer::new(String::new())
            .append_pair("_token", token)
            .append_pair("_dlt", &dlt)
            .finish(),
    )
}

fn jio(l: &Link, p: &Page, w: &mut Web<'_>) -> Result<Value, Error> {
    w.seed_domain(l.site, "adb", "1");
    let mut headers = HeaderMap::new();
    headers.insert(
        header::ORIGIN,
        HeaderValue::from_str(&format!("https://www.{}", l.site)).map_err(|_| Error::Protocol)?,
    );
    let (next, _) = submit(w, p, "method", &headers)?;
    let raw = first(
        rx!(r#"window\.location\.href\s*=\s*["'](https?://[^"']+)"#),
        &next.body,
    )
    .ok_or(Error::Protocol)?;
    let redirect = join(&p.url, &decode(raw))?;
    let referer = redirect
        .query_pairs()
        .find(|(k, _)| k == "url")
        .ok_or(Error::Protocol)?
        .1;
    let url = Url::parse(&referer).map_err(|_| Error::Protocol)?;
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(Error::Protocol);
    }
    headers.insert(
        header::REFERER,
        HeaderValue::from_str(url.as_str()).map_err(|_| Error::Protocol)?,
    );
    let second = checked(w.page_with_headers(Method::Get, &p.url, &headers)?)?;
    let config = first(
        rx!(r"const downloadConfig\s*=\s*(\{.*?\})\s*;?\s*(?:<|\n|$)"),
        &second.body,
    )
    .ok_or(Error::Protocol)?;
    let v: Value = serde_json::from_str(config).map_err(|_| Error::Protocol)?;
    if v["captcha"] == 1 {
        return Err(Error::CaptchaRequired);
    }
    let (last, _) = submit(w, &second, "down_2Form", &headers)?;
    w.seed_domain(l.site, "rqf", &l.fid);
    let (token, _) = csrf(&last)?;
    generate(
        w,
        l,
        headers,
        url::form_urlencoded::Serializer::new(String::new())
            .append_pair("_token", token)
            .finish(),
    )
}
