use super::{
    Error, HeaderMap, HeaderValue, Item, Link, Method, Page, Web, decode, delay, first, header,
    join,
    pages::{attr, checked, json},
    rx, size, url_name, video,
};
use scraper::{Html, Selector};
use url::form_urlencoded::Serializer;

fn csrf(page: &Page) -> Result<&str, Error> {
    first(rx!(r#"csrf-token["']\s+content=["']([^"']+)"#), &page.body).ok_or(Error::Protocol)
}

pub(super) fn pan(
    link: &Link,
    web: &mut Web<'_>,
    page: &Page,
    download: bool,
    answer: Option<&str>,
) -> Result<Item, Error> {
    let raw = first(rx!(r#"data-page="([^"]+)""#), &page.body).ok_or(Error::Protocol)?;
    let data = json(&decode(&raw.replace("&quot;", "\"")))?;
    let file = &data["props"]["file"];
    if file.is_null() {
        return Err(Error::NotFound);
    }
    let fid = attr(file, "file_short_url").or_else(|_| attr(file, "file_id"))?;
    let mut item = Item {
        name: format!(
            "{}.{}",
            attr(file, "file_name")?,
            attr(file, "file_extension")?
        ),
        size: file["file_size"].as_u64(),
        id: Some(format!("{}://{fid}", link.site)),
        ..Item::default()
    };
    if download {
        if file["vipfile"] == true || file["vipfile"] == 1 {
            return Err(Error::AccountRequired);
        }
        let code = answer.ok_or(Error::CaptchaRequired)?;
        if !rx!(r"^[A-Z0-9_-]+$").is_match(fid) {
            return Err(Error::Protocol);
        }
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://www.116pan.xyz"),
        );
        headers.insert(
            "x-requested-with",
            HeaderValue::from_static("XMLHttpRequest"),
        );
        let body = serde_json::json!({"_token":csrf(page)?,"captcha":code,"click_pos":"50,50","screen":"1920x1080","ref":"","type":""});
        let target = join(&page.url, &format!("/f/{fid}/generate-download"))?;
        let result = web.page_with_headers(Method::Post(body.to_string()), &target, &headers)?;
        let data = json(&checked(link.site, result)?.body)?;
        if data["captcha_error"] == true {
            return Err(Error::CaptchaRequired);
        }
        item.direct = Some(attr(&data, "download_url")?.to_owned());
    }
    Ok(item)
}

pub(super) fn file(
    link: &Link,
    web: &mut Web<'_>,
    page: &Page,
    download: bool,
    answer: Option<&str>,
) -> Result<Item, Error> {
    let b = &page.body;
    let (name, bytes) = match link.site {
        "axfc.net" => (
            first(rx!(r"Download [0-9]+\.[^(]*\(([^<]+)\)\s*</h2>"), b),
            first(rx!(r"Size\s*</b>\s*</span>\s*<span[^>]*>([^<]+)"), b),
        ),
        "toplik.pl" => (
            first(rx!(r"<h4[^>]*>\s*([^<]+)"), b),
            first(rx!(r"Rozmiar</span>\s*<span[^>]*>([^<]+)"), b),
        ),
        _ => (
            first(rx!(r#"class=["']file-title[^"']*["'][^>]*>([^<]+)"#), b),
            first(rx!(r"Download[^<]*\(([0-9.]+ [a-z]{1,5})\)"), b),
        ),
    };
    let fallback = if link.site == "toplik.pl" {
        page.url.path().rsplit('/').next().and_then(url_name)
    } else {
        None
    };
    let mut item = Item {
        name: name
            .map(str::to_owned)
            .or(fallback)
            .unwrap_or_else(|| link.fid.clone()),
        size: bytes.and_then(|s| size(s, Some(true))),
        ..Item::default()
    };
    if download {
        match link.site {
            "upfiles.com" => {
                item.post = Some(upfiles(web, page, answer)?);
                item.direct = Some("/file/go".to_owned());
            }
            "toplik.pl" if video::source(b).is_some() => {
                let mut url = join(&page.url, video::source(b).ok_or(Error::Protocol)?)?;
                let pairs: Vec<_> = url
                    .query_pairs()
                    .into_owned()
                    .filter(|(k, v)| k != "preview" || v != "1")
                    .collect();
                url.set_query(None);
                if !pairs.is_empty() {
                    url.query_pairs_mut().extend_pairs(pairs);
                }
                item.direct = Some(url.into());
            }
            _ => submit(link, web, page, answer, &mut item)?,
        }
    }
    Ok(item)
}

fn submit(
    link: &Link,
    web: &mut Web<'_>,
    page: &Page,
    answer: Option<&str>,
    item: &mut Item,
) -> Result<(), Error> {
    let axfc = link.site == "axfc.net";
    let doc = Html::parse_document(&page.body);
    let forms = Selector::parse("form").map_err(|_| Error::Protocol)?;
    let inputs = Selector::parse("input[name]").map_err(|_| Error::Protocol)?;
    let form = doc
        .select(&forms)
        .find(|f| {
            if axfc {
                f.attr("action").is_some_and(|s| s.ends_with("dl2.pl"))
            } else {
                f.select(&inputs)
                    .any(|i| i.attr("name") == Some("csrf_token"))
            }
        })
        .ok_or(Error::Protocol)?;
    let action = form.attr("action").unwrap_or(page.url.as_str());
    let mut target = join(&page.url, action)?;
    if target.origin() != page.url.origin() {
        return Err(Error::Protocol);
    }
    let mut body = Serializer::new(String::new());
    for field in form.select(&inputs) {
        let name = field.attr("name").ok_or(Error::Protocol)?;
        if matches!(name, "cpt" | "cf-turnstile-response") {
            continue;
        }
        let value = if name == "keyword" {
            link.key.as_deref().ok_or(Error::Restricted)?
        } else {
            field.attr("value").unwrap_or_default()
        };
        body.append_pair(name, value);
    }
    if !axfc {
        body.append_pair(
            "cf-turnstile-response",
            answer.ok_or(Error::CaptchaRequired)?,
        );
        item.direct = Some(target.into());
        item.post = Some(body.finish());
        return Ok(());
    }
    if page.body.contains("/u/captcha.pl") {
        body.append_pair("cpt", answer.ok_or(Error::CaptchaRequired)?);
    }
    let method = if form
        .attr("method")
        .is_some_and(|s| s.eq_ignore_ascii_case("post"))
    {
        Method::Post(body.finish())
    } else {
        target.set_query(Some(&body.finish()));
        Method::Get
    };
    let result = checked(link.site, web.page(method, &target)?)?;
    let next = first(
        rx!(r#"href=["']([^"']+)["'][^>]*>\s*＜\s*Download"#),
        &result.body,
    )
    .ok_or(Error::Protocol)?;
    let result = checked(link.site, web.page(Method::Get, &join(&result.url, next)?)?)?;
    item.direct = first(
        rx!(r#"href=["']([^"']+)["'][^>]*>\s*To start download"#),
        &result.body,
    )
    .map(str::to_owned);
    Ok(())
}

fn upfiles(web: &mut Web<'_>, page: &Page, answer: Option<&str>) -> Result<String, Error> {
    let token = csrf(page)?;
    let mut first_step = Serializer::new(String::new());
    first_step
        .append_pair("_token", token)
        .append_pair("download_type", "free");
    let config = checked(
        "upfiles.com",
        web.page(Method::Post(first_step.finish()), &page.url)?,
    )?;
    let vars = json(
        first(
            rx!(r#"id=["']app-config["']>(\{.*?\})</script>"#),
            &config.body,
        )
        .ok_or(Error::Protocol)?,
    )?;
    let mut second = Serializer::new(String::new());
    if !vars["captchatype"].is_null() || vars["captcha_download"] == true {
        let response = answer.ok_or(Error::CaptchaRequired)?;
        if vars["turnstile_site_key"].is_string() {
            second.append_pair("cf-turnstile-response", response);
        } else {
            second.append_pair("g-recaptcha-response", response);
            if vars["captchatype"] == "hcaptcha_checkbox" {
                second.append_pair("h-captcha-response", response);
            }
        }
    }
    second
        .append_pair("_token", token)
        .append_pair("action", "captcha");
    let view = checked(
        "upfiles.com",
        web.page(Method::Post(second.finish()), &config.url)?,
    )?;
    let value = first(
        rx!(r#"view_form_data["']\s+value=["']([^"']+)"#),
        &view.body,
    )
    .ok_or(Error::Protocol)?;
    let seconds = first(
        rx!(r#"class=["']timer-value["'][^>]*>\s*([0-9]+)"#),
        &view.body,
    )
    .and_then(|s| s.parse().ok())
    .ok_or(Error::Protocol)?;
    if seconds > 120 {
        return Err(delay(seconds));
    }
    web.pause(seconds)?;
    let mut last = Serializer::new(String::new());
    last.append_pair("_token", token)
        .append_pair("view_form_data", value);
    Ok(last.finish())
}
