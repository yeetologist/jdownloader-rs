mod metadata;
mod slow;
use super::{
    Error, HeaderMap, HeaderValue, Item, Link, Method, Page, Url, Web, decode, first, rest, rx,
    validate, wait,
};
use scraper::{Html, Selector};
use sha2::{Digest, Sha256};

pub(super) fn errors(page: &Page) -> Result<(), Error> {
    validate(page)?;
    let b = &page.body;
    if rx!("server with file not found").is_match(b) {
        return Err(Error::Unavailable(3600));
    }
    if rx!("file not found|404 not found|page not found|file was deleted by owner").is_match(b)
        || rx!("Datei existiert nicht|REMOVED DMCA|404 ARQUIVO|Arquivo Temporariamente Indisponivel").is_match(b)
        || rx!("ARQUIVO DELATADO|O arquivo Não foi encotrado|Az adott fájl (?:nem létezik|már nem elérhető)").is_match(b)
        || rx!("you don't have permission to access this folder|SmartErrors powered by").is_match(b)
    {
        return Err(Error::Missing);
    }
    if rx!("file size is larger than|only with premium|available only for Premium").is_match(b)
        || rx!("by Premium Member only|Downloading is a Premium feature|slow_dl_error_text")
            .is_match(b)
        || page.url.path() == "/only_premium.php"
    {
        return Err(Error::Premium);
    }
    if let Some(minutes) = first(rx!(r"wait (\d+) minutes before downloading next file"), b)
        .and_then(|s| s.parse::<u64>().ok())
    {
        let extra = if page
            .url
            .host_str()
            .is_some_and(|h| super::on_domain(h, "upstore.net"))
        {
            60
        } else {
            0
        };
        return Err(Error::RateLimited(
            minutes.saturating_mul(60).saturating_add(extra),
        ));
    }
    if rx!("BAIXE SIMULTANEAMENTE COM VELOCIDADE MÁXIMA").is_match(b) {
        return Err(Error::RateLimited(300));
    }
    if rx!("limit for today|several files recently").is_match(b) {
        return Err(Error::RateLimited(
            if page
                .url
                .host_str()
                .is_some_and(|h| super::on_domain(h, "mountfile.net"))
            {
                3600
            } else {
                10800
            },
        ));
    }
    if rx!("All slots for the slow download|server for free downloads is overloaded").is_match(b)
        || rx!("server with your file is temporarily unavailable|download link has expired|under maintenance").is_match(b)
    {
        return Err(Error::Unavailable(1800));
    }
    if rx!("no slots for free users").is_match(b) {
        return Err(Error::Unavailable(600));
    }
    if page.url.as_str().contains("maximum+concurrent+downloads") {
        return Err(Error::RateLimited(60));
    }
    if page.url.as_str().contains("Could+not+open+file") {
        return Err(Error::Unavailable(300));
    }
    Ok(())
}

pub(super) fn read(
    link: &Link,
    web: &mut Web<'_>,
    download: bool,
    token: Option<&str>,
) -> Result<Item, Error> {
    let mut headers = HeaderMap::new();
    match link.host {
        "file4go.net" => {
            for name in [
                "animesonline",
                "musicasab",
                "poup",
                "noadvtday",
                "hellpopab",
            ] {
                web.seed_domain(link.host, name, if name == "noadvtday" { "0" } else { "1" });
            }
        }
        "upstore.net" => web.seed_domain(link.host, "lang", "en"),
        "uploadgig.com" => {
            headers.insert("direct", HeaderValue::from_static("1"));
        }
        _ => {}
    }
    let mut page = web.page_with_headers(Method::Get, &link.url, &headers)?;
    validate(&page)?;
    if link.host == "uploader.jp"
        && let Some(age) = form(
            &page,
            r#"form:has(input[name="q"][value="age_confirmation"])"#,
        )?
    {
        page = age.submit(web, false)?;
    }
    if let Err(e) = errors(&page)
        && (download || e == Error::Missing)
    {
        return Err(e);
    }
    let mut item = metadata::read(link, &page)?;
    if !download {
        return Ok(item);
    }
    match link.host {
        "fast2share.com" => return Err(Error::Account),
        "androidfilehost.com" => rest::mirrors(link, web, &mut item)?,
        "file-upload.net" => german(web, &page, &mut item, token)?,
        "uploadgig.com" => item.direct(&slow::gig(link, web, &page, token)?)?,
        "upstore.net" | "mountfile.net" => item.direct(&slow::resolve(link, web, page, token)?)?,
        "file4go.net" | "uploader.jp" => create(link, web, &page, &mut item, token)?,
        "upfile.vn" => {
            let hash = Sha256::digest(format!("{}7891", link.fid));
            let mut body = String::from("Token=");
            for byte in hash {
                use std::fmt::Write;
                write!(body, "{byte:02X}").map_err(|_| Error::Invalid)?;
            }
            let response = web.page(Method::Post(body), &page.url)?;
            errors(&response)?;
            let result = rest::json_body(&response)?;
            item.direct(rest::string(&result["Link"])?)?;
            wait(web, 4004)?;
        }
        _ => return Err(Error::Invalid),
    }
    Ok(item)
}

fn german(
    web: &mut Web<'_>,
    page: &Page,
    item: &mut Item,
    token: Option<&str>,
) -> Result<(), Error> {
    if page.url.path().contains("view") {
        let raw = first(
            rx!(r#"<a\s+href=["']([^"']+)["']\s+rel=["']lightbox"#),
            &page.body,
        )
        .ok_or(Error::Invalid)?;
        item.media
            .push(page.url.join(&decode(raw)).map_err(|_| Error::Invalid)?);
        return Ok(());
    }
    let ajax;
    let source = if let Some(raw) = first(
        rx!(r#"["'](/downloadbutton\.php\?name=[^"']+)"#),
        &page.body,
    ) {
        let url = page.url.join(&decode(raw)).map_err(|_| Error::Invalid)?;
        ajax = web.page_with_headers(Method::Get, &url, &rest::xhr())?;
        errors(&ajax)?;
        &ajax
    } else {
        page
    };
    let mut download = form(source, r#"form[action*="/download"]"#)?.ok_or(Error::Invalid)?;
    if !rx!(r"^/download\d*\.php$").is_match(download.url.path()) {
        return Err(Error::Invalid);
    }
    download.challenge(token)?;
    let (url, method) = download.request();
    if let Method::Post(body) = method {
        item.post = Some(body);
    }
    item.media.push(url);
    Ok(())
}

fn create(
    link: &Link,
    web: &mut Web<'_>,
    page: &Page,
    item: &mut Item,
    token: Option<&str>,
) -> Result<(), Error> {
    let jp = link.host == "uploader.jp";
    let selector = if jp {
        "form[name=agree]"
    } else {
        r#"form[action*="getdownload"]"#
    };
    let mut download = match form(page, selector)? {
        Some(form) => form,
        None if jp => form(page, "form")?.ok_or(Error::Invalid)?,
        None => form(page, r#"form:has(input[value*="CRIAR DOWNLOAD"])"#)?.ok_or(Error::Invalid)?,
    };
    if download.field("password").is_some() {
        return Err(Error::Password);
    }
    download.challenge(token)?;
    let response = download.submit(web, false)?;
    let b = &response.body;
    let raw = if jp {
        let raw = first(
            rx!(r#"["'](https://d(?:ownload|l)(?:x|\d+)\.getuploader\.com/[^"']+)["']"#),
            b,
        )
        .ok_or(Error::Invalid)?;
        wait(web, 6000)?;
        raw
    } else {
        item.chunks = 2;
        first(rx!(r#"href=["']([^"']+)["']>\s*Download"#), b)
            .or_else(|| {
                first(
                    rx!(r#"class=["']novobotao download["'][^>]*href=["']([^"']+)"#),
                    b,
                )
            })
            .ok_or(Error::Invalid)?
    };
    item.media.push(
        response
            .url
            .join(&decode(raw))
            .map_err(|_| Error::Invalid)?,
    );
    Ok(())
}

pub(super) struct Form {
    url: Url,
    post: bool,
    fields: Vec<(String, String)>,
    html: String,
}
pub(super) fn form(page: &Page, selector: &str) -> Result<Option<Form>, Error> {
    let doc = Html::parse_document(&page.body);
    let forms = Selector::parse(selector).map_err(|_| Error::Invalid)?;
    let inputs = Selector::parse("input[name], button[name]").map_err(|_| Error::Invalid)?;
    let mut matches = doc.select(&forms);
    let Some(node) = matches.next() else {
        return Ok(None);
    };
    if selector == "form" && matches.next().is_some() {
        return Err(Error::Invalid);
    }
    let url = page
        .url
        .join(node.attr("action").unwrap_or(""))
        .map_err(|_| Error::Invalid)?;
    let post = node
        .attr("method")
        .is_some_and(|v| v.eq_ignore_ascii_case("post"));
    let fields = node
        .select(&inputs)
        .filter(|i| {
            i.attr("disabled").is_none()
                && (!matches!(i.attr("type"), Some("checkbox" | "radio"))
                    || i.attr("checked").is_some())
        })
        .filter_map(|i| {
            Some((
                i.attr("name")?.to_owned(),
                i.attr("value").unwrap_or("").to_owned(),
            ))
        })
        .collect();
    Ok(Some(Form {
        url,
        post,
        fields,
        html: node.html(),
    }))
}

impl Form {
    fn field(&self, key: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
    pub(super) fn put(&mut self, key: &str, value: &str) {
        self.fields.retain(|(k, _)| k != key);
        self.fields.push((key.to_owned(), value.to_owned()));
    }
    fn challenge(&mut self, token: Option<&str>) -> Result<(), Error> {
        if rx!("g-recaptcha|grecaptcha.render|h-captcha|hcaptcha.com").is_match(&self.html) {
            let token = token.ok_or(Error::Captcha)?;
            self.put("g-recaptcha-response", token);
            if rx!("h-captcha|hcaptcha.com").is_match(&self.html) {
                self.put("h-captcha-response", token);
            }
        }
        Ok(())
    }
    fn request(mut self) -> (Url, Method) {
        if self.post {
            let body = url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs(self.fields)
                .finish();
            (self.url, Method::Post(body))
        } else {
            if !self.fields.is_empty() {
                self.url.query_pairs_mut().extend_pairs(self.fields);
            }
            (self.url, Method::Get)
        }
    }
    pub(super) fn submit(self, web: &mut Web<'_>, ajax: bool) -> Result<Page, Error> {
        let (url, method) = self.request();
        let headers = if ajax { rest::xhr() } else { HeaderMap::new() };
        let page = web.page_with_headers(method, &url, &headers)?;
        errors(&page)?;
        Ok(page)
    }
}
