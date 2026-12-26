use super::{
    Api, Error, File, HeaderMap, HeaderValue, Link, Method, Page, Session, Url, Value, first,
    header, hostweb, join, rx, size, web::checked,
};
use scraper::{Html, Selector};
use url::form_urlencoded::Serializer;

pub(super) fn json(body: &str) -> Result<Value, Error> {
    serde_json::from_str(body).map_err(|_| Error::Unavailable(300))
}

pub(super) fn field<'a>(data: &'a Value, key: &str) -> Result<&'a str, Error> {
    data[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or(Error::Invalid)
}

pub(super) fn turnstile(answer: Option<&str>) -> Result<String, Error> {
    Ok(Serializer::new(String::new())
        .append_pair("cf-turnstile-response", answer.ok_or(Error::Captcha)?)
        .finish())
}

fn kraken_form(page: &Page, answer: Option<&str>) -> Result<(Url, String), Error> {
    let doc = Html::parse_document(&page.body);
    let forms = Selector::parse("form[action*='download/']").map_err(|_| Error::Invalid)?;
    let form = doc.select(&forms).next().ok_or(Error::Invalid)?;
    let action = join(&page.url, form.attr("action").ok_or(Error::Invalid)?)?;
    if action.origin() != page.url.origin() {
        return Err(Error::Refused);
    }
    let inputs = Selector::parse("input[name]:not([disabled])").map_err(|_| Error::Invalid)?;
    let mut data = Serializer::new(String::new());
    for node in form.select(&inputs) {
        let name = node.attr("name").ok_or(Error::Invalid)?;
        if name != "cf-turnstile-response"
            && !matches!(node.attr("type"), Some("submit" | "button" | "file"))
        {
            data.append_pair(name, node.attr("value").unwrap_or_default());
        }
    }
    data.append_pair("cf-turnstile-response", answer.ok_or(Error::Captcha)?);
    Ok((action, data.finish()))
}

fn kraken_json(page: &Page) -> Result<Value, Error> {
    let data = json(&page.body)?;
    if data["status"]
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case("error"))
    {
        return Err(
            if data["msg"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case("captcha not valid"))
            {
                Error::Captcha
            } else {
                Error::Unavailable(300)
            },
        );
    }
    Ok(data)
}

impl File {
    pub(super) fn challenge(
        &mut self,
        s: &mut Session<'_, impl Api>,
        link: &Link,
        download: bool,
        answer: Option<&str>,
    ) -> Result<(), Error> {
        let id = &link.id;
        let kraken = self.host == "krakenfiles.com";
        if kraken {
            let page = checked(s.page(Method::Get, &join(&link.url, &format!("/json/{id}"))?)?)?;
            let data = kraken_json(&page)?;
            if !data["hash"]
                .as_str()
                .is_some_and(|h| h.eq_ignore_ascii_case(id))
            {
                return Err(Error::Missing);
            }
            self.metadata(
                Some(field(&data, "title")?),
                data["size"]
                    .as_str()
                    .and_then(|n| size(n, None))
                    .or_else(|| data["size"].as_u64()),
            );
        } else {
            let page = checked(s.page(
                Method::Post(format!("hash[]={id}")),
                &join(&link.url, "/api/check-file")?,
            )?)?;
            let items = json(&page.body)?;
            let [item] = items.as_array().ok_or(Error::Invalid)?.as_slice() else {
                return Err(Error::Invalid);
            };
            if item["exist"] != true {
                return Err(Error::Missing);
            }
            self.metadata(Some(field(item, "name")?), item["size"].as_u64());
        }
        if !download {
            self.info.restriction = Some(Error::Captcha);
            return Ok(());
        }
        let page = checked(s.page(Method::Get, &link.url)?)?;
        let (url, body) = if kraken {
            kraken_form(&page, answer)?
        } else {
            if !rx!(r"sitekey\s*:\s*'[^']+'").is_match(&page.body) {
                return Err(Error::Invalid);
            }
            (page.url, turnstile(answer)?)
        };
        let result = checked(s.page(Method::Post(body), &url)?)?;
        let data = if kraken {
            kraken_json(&result)?
        } else {
            json(&result.body)?
        };
        self.media = join(
            &result.url,
            field(&data, if kraken { "url" } else { "link" })?,
        )?;
        self.referer = Some(result.url);
        Ok(())
    }

    pub(super) fn rootz(
        &mut self,
        s: &mut Session<'_, impl Api>,
        link: &Link,
    ) -> Result<(), Error> {
        let page = checked(s.page(Method::Get, &link.url)?)?;
        let clean = page.body.replace("\\\"", "\"");
        let value = first(rx!(r#"pageToken"\s*:\s*"([^"]+)""#), &clean).ok_or(Error::Invalid)?;
        let mut token = HeaderValue::from_str(value).map_err(|_| Error::Invalid)?;
        token.set_sensitive(true);
        let mut h = HeaderMap::new();
        h.insert("x-page-token", token.clone());
        h.insert(
            header::REFERER,
            HeaderValue::from_str(page.url.as_str()).map_err(|_| Error::Invalid)?,
        );
        let api = join(
            &page.url,
            &format!("/api/files/download-by-short/{}", link.id),
        )?;
        s.api.pause(std::time::Duration::from_millis(250));
        let response = s.get_headers(&api, &h)?;
        match response.status().as_u16() {
            404 => return Err(Error::Missing),
            401 => return Err(Error::Account),
            403 => return Err(Error::Refused),
            200 => (),
            _ => return Err(Error::Unavailable(300)),
        }
        let data = &json(&hostweb::read_text(response)?)?["data"];
        if data["status"] == "deleted" {
            return Err(Error::Missing);
        }
        let file = field(data, "fileId")?;
        if !rx!(r"^[a-z0-9_-]+$").is_match(file) {
            return Err(Error::Invalid);
        }
        self.metadata(Some(field(data, "fileName")?), data["size"].as_u64());
        self.media = join(&api, &format!("/api/files/proxy-download/{file}"))?;
        self.token = Some(token);
        self.referer = Some(api);
        Ok(())
    }

    pub(super) fn work(
        &mut self,
        s: &mut Session<'_, impl Api>,
        link: &Link,
        download: bool,
    ) -> Result<(), Error> {
        let p = checked(s.page(Method::Get, &link.url)?)?;
        let b = &p.body;
        let id = &link.id;
        if rx!(r#"img/404\.jpg"|>Whoops! 404|> Datei gesperrt"#).is_match(b) {
            return Err(Error::Missing);
        }
        if b.contains("passwordprotected_file_password") {
            let report = checked(s.page(Method::Get, &join(&p.url, &format!("/report/{id}"))?)?)?;
            self.metadata(
                first(rx!(r"<b>\s*Datei\s*:\s*([^<]+)</b>"), &report.body),
                None,
            );
            self.info.restriction = Some(Error::Password);
            return Ok(());
        }
        let name = first(
            rx!(r"Dateiname\s*:\s*(?:&nbsp;)?\s*</td>\s*<td[^>]*>([^<]+)"),
            b,
        )
        .or_else(|| first(rx!(r#"class="intro">\s*<b>([^<]+)"#), b))
        .or_else(|| first(rx!(r"<title>([^<]+)"), b));
        let raw = first(
            rx!(r"Dateigröße:\s*(?:&nbsp;)?\s*</td>\s*<td[^>]*>([^<]+)"),
            b,
        )
        .or_else(|| first(rx!(r"(\d+(?:\.\d+)?\s*(?:KB|MB|GB|Bytes?|\bB)\b)"), b));
        self.metadata(name, raw.and_then(|n| size(n, None)));
        if !download {
            return Ok(());
        }
        checked(s.page(Method::Get, &join(&p.url, &format!("/start/{id}"))?)?)?;
        let mut h = HeaderMap::new();
        h.insert(
            "x-requested-with",
            HeaderValue::from_static("XMLHttpRequest"),
        );
        h.insert(
            header::ACCEPT,
            HeaderValue::from_static("application/json, text/javascript, */*; q=0.01"),
        );
        let api = join(&p.url, &format!("/api/file/getDownloadServer/{id}"))?;
        let result = checked(s.page_with_headers(Method::Get, &api, &h)?)?;
        let data = json(&result.body)?;
        if data["success"] == false {
            return Err(Error::Unavailable(1800));
        }
        self.media = join(
            &p.url,
            field(&data["data"], "url").map_err(|_| Error::Unavailable(600))?,
        )?;
        self.referer = Some(p.url);
        Ok(())
    }
}
