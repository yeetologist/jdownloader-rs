use super::{
    Error, HeaderMap, HeaderValue, Item, Link, Method, Page, Url, Value, Web, first, header, join,
    pages::{checked, get},
    rx, size,
};
use scraper::{Html, Selector};
use url::form_urlencoded::Serializer;

struct Form {
    url: Url,
    post: Option<String>,
}
fn form(p: &Page, selector: &str, fallback: bool) -> Result<Form, Error> {
    let doc = Html::parse_document(&p.body);
    let select = Selector::parse(selector).map_err(|_| Error::Protocol)?;
    let all = Selector::parse("form").map_err(|_| Error::Protocol)?;
    let f = doc
        .select(&select)
        .next()
        .or_else(|| {
            let mut forms = doc.select(&all);
            let only = forms.next()?;
            (fallback && forms.next().is_none()).then_some(only)
        })
        .ok_or(Error::Protocol)?;
    let mut url = p
        .url
        .join(f.attr("action").unwrap_or_default())
        .map_err(|_| Error::InvalidUrl)?;
    if url.origin() != p.url.origin() {
        return Err(Error::InvalidUrl);
    }
    let mut data = Serializer::new(String::new());
    for field in f.select(&Selector::parse("input[name]").map_err(|_| Error::Protocol)?) {
        if field.attr("disabled").is_some()
            || matches!(field.attr("type"), Some("submit" | "file" | "button"))
            || matches!(field.attr("type"), Some("radio" | "checkbox"))
                && field.attr("checked").is_none()
        {
            continue;
        }
        if let Some(k) = field.attr("name") {
            data.append_pair(k, field.attr("value").unwrap_or_default());
        }
    }
    let body = data.finish();
    let post = if f
        .attr("method")
        .is_some_and(|s| s.eq_ignore_ascii_case("post"))
    {
        Some(body)
    } else {
        if !body.is_empty() {
            url.set_query(Some(&body));
        }
        None
    };
    Ok(Form { url, post })
}
fn submit(web: &mut Web<'_>, f: Form) -> Result<Page, Error> {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::ORIGIN,
        HeaderValue::from_str(&f.url.origin().ascii_serialization())
            .map_err(|_| Error::InvalidUrl)?,
    );
    checked(web.page_with_headers(f.post.map_or(Method::Get, Method::Post), &f.url, &headers)?)
}

pub(super) fn stream(
    l: &Link,
    web: &mut Web<'_>,
    p: &Page,
    download: bool,
    item: &mut Item,
) -> Result<(), Error> {
    let b = &p.body;
    let mut name = first(rx!(r"<h5[^>]*>([^<]+)"), b)
        .map_or_else(|| format!("Video #{}", l.id), str::to_owned);
    if !name.to_ascii_lowercase().ends_with(".mp4") {
        name.push_str(".mp4");
    }
    item.name = name;
    if !download {
        return Ok(());
    }
    if let Some(raw) = rx!(r#"["'](/?download_page\.php\?v(?:ideo_id)?=([a-z0-9]+))["']"#)
        .captures_iter(b)
        .find_map(|c| (c.get(2)?.as_str() == l.id).then_some(c.get(1)?.as_str()))
    {
        let next = get(web, &join(&p.url, raw)?)?;
        let f = form(
            &next,
            "form:has(input[name=video_id]), form:has(input[name=v])",
            false,
        )?;
        item.media = Some(f.url);
        item.post = f.post;
    } else {
        let id = first(rx!(r"const\s+videoId\s*=\s*([0-9]+)"), b).ok_or(Error::Protocol)?;
        item.direct(&p.url, &format!("/stream.php?id={id}&type=video"))?;
    }
    Ok(())
}
pub(super) fn f2h(
    web: &mut Web<'_>,
    p: &Page,
    download: bool,
    item: &mut Item,
) -> Result<(), Error> {
    let b = &p.body;
    if rx!(r#"http-equiv=["']refresh"#).is_match(b) || !b.contains("fa fa-download") {
        return Err(Error::NotFound);
    }
    if let Some(name) = first(rx!(r#"itemprop=["']name["']>([^<]+)"#), b) {
        item.name = name.into();
    }
    item.size = first(
        rx!(
            r#"(?:itemprop=["']contentSize["'] content=["']|<br>\s*\(|<span>\(\s*)([\d.,]+\s*\w+)"#
        ),
        b,
    )
    .and_then(|s| size(s, Some(true)));
    if !download {
        return Ok(());
    }
    let response;
    let page = if rx!(r"<form\b").is_match(b) {
        response = submit(web, form(p, r#"form[action*="/thanks/"]"#, true)?)?;
        &response
    } else {
        p
    };
    let raw = first(
        rx!(r#"["']((?:(?:https?:)?//[^/]+)?/files/[a-z0-9]+\|[^<>"']+)"#),
        &page.body,
    )
    .ok_or(Error::Protocol)?;
    item.direct(&page.url, raw)
}

pub(super) fn fast(
    web: &mut Web<'_>,
    p: &Page,
    download: bool,
    item: &mut Item,
) -> Result<(), Error> {
    let follow;
    let p = if let Some(raw) = first(rx!(r#"top\.location\.href\s*=\s*['"]([^'"]+)"#), &p.body) {
        let next = join(&p.url, raw)?;
        if next.path() == "/" {
            return Err(Error::AccountRequired);
        }
        follow = get(web, &next)?;
        &follow
    } else {
        p
    };
    if p.url.path() == "/" {
        return Err(Error::AccountRequired);
    }
    if p.downloadable {
        item.media = Some(p.url.clone());
        return Ok(());
    }
    let b = &p.body;
    if let Some(name) = first(rx!(r#"<h1\s+title\s*=\s*["']([^"']+)"#), b)
        .or_else(|| first(rx!(r"<title>([^<]+?)\s*\|\s*FastShare\."), b))
        .or_else(|| first(rx!(r"<span style=color:black;>([^<]+)"), b))
    {
        item.name = name.into();
    }
    item.size = first(
        rx!(r#"(?:Velikost|Size|footer-video-size)[^0-9]{0,100}([\d.,]+\s*(?:&nbsp;)?[KMGT]?B)"#),
        b,
    )
    .and_then(|s| size(s, Some(true)));
    if !download {
        return Ok(());
    }
    if let Some(raw) =
        first(rx!(r#"["'](https?://[^/"']+/download\.php[^"']*)"#), b).or_else(|| {
            first(
                rx!(r#"class=["']speed["']>\s*<a href\s*=\s*["']([^"']+)"#),
                b,
            )
        })
    {
        return item.direct(&p.url, raw);
    }
    let action = first(rx!(r#"=["'](/free/[^"']+)"#), b).ok_or(Error::Protocol)?;
    let next = checked(web.page(Method::Post(String::new()), &join(&p.url, action)?)?)?;
    if next.downloadable {
        item.media = Some(next.url);
        return Ok(());
    }
    let raw = first(rx!(r#"top\.location\.href\s*=\s*['"]([^'"]+)"#), &next.body)
        .ok_or(Error::Protocol)?;
    item.direct(&next.url, raw)
}

pub(super) fn generate(
    l: &Link,
    web: &mut Web<'_>,
    p: &Page,
    download: bool,
    item: &mut Item,
) -> Result<(), Error> {
    let b = &p.body;
    if let Some(name) = first(rx!(r#"class=["']text-break h3["'][^>]*>([^<]+)"#), b) {
        item.name = name.into();
    }
    item.size = first(
        rx!(r"(?:Size\s*:\s*</span>\s*|<span>\s*\()([\d.,]+\s*\w+)"),
        b,
    )
    .and_then(|s| size(s, Some(true)));
    if !download {
        return Ok(());
    }
    let omfo = l.site == "omfo.space";
    let domain = p.url.host_str().ok_or(Error::InvalidUrl)?;
    if !omfo {
        web.seed_domain(domain, "adb", "1");
    }
    let f = form(p, "form:has(input[name=method][value=free])", !omfo)?;
    let next = submit(web, f)?;
    let last = submit(web, form(&next, "form#down_2Form", !omfo)?)?;
    let csrf = first(
        rx!(r#"name=["']csrf-token["']\s+content=["']([^"']+)"#),
        &last.body,
    )
    .ok_or(Error::Protocol)?;
    let mut headers = HeaderMap::new();
    headers.insert(
        header::ORIGIN,
        HeaderValue::from_str(&last.url.origin().ascii_serialization())
            .map_err(|_| Error::InvalidUrl)?,
    );
    headers.insert(
        header::ACCEPT,
        HeaderValue::from_static("application/json, text/javascript, */*; q=0.01"),
    );
    headers.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    let body = Serializer::new(String::new())
        .append_pair("_token", csrf)
        .finish();
    let endpoint = join(&last.url, &format!("/{}/file/generate", l.id))?;
    web.seed_domain(endpoint.host_str().ok_or(Error::InvalidUrl)?, "rqf", &l.id);
    let result = checked(web.page_with_headers(Method::Post(body), &endpoint, &headers)?)?;
    let data: Value = serde_json::from_str(&result.body).map_err(|_| Error::Protocol)?;
    if !data["error"].is_null() {
        return Err(Error::Restricted);
    }
    item.direct(
        &result.url,
        data["download_link"].as_str().ok_or(Error::Protocol)?,
    )
}
