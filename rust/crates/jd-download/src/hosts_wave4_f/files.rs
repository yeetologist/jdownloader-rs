use super::{
    Error, HeaderMap, HeaderValue, Url, Visit, checked, first, header, header_value, hostweb, join,
    parse_json, rx, size, validate, wait, xhr,
};
use chrono::Timelike;
use scraper::{Html, Selector};

pub(super) fn berlin_seconds() -> u32 {
    chrono::Utc::now()
        .with_timezone(&chrono_tz::Europe::Berlin)
        .num_seconds_from_midnight()
}

fn form(base: &Url, b: &str, selector: &str) -> Result<(Url, Option<String>), Error> {
    let doc = Html::parse_document(b);
    let forms = Selector::parse(selector).map_err(|_| Error::Protocol)?;
    let inputs = Selector::parse("input[name],button[name]").map_err(|_| Error::Protocol)?;
    let node = doc.select(&forms).next().ok_or(Error::Protocol)?;
    let mut url = base
        .join(node.attr("action").unwrap_or(""))
        .map_err(|_| Error::Protocol)?;
    if url.scheme() == "http" && base.scheme() == "https" {
        return Err(Error::InvalidUrl);
    }
    let mut fields = url::form_urlencoded::Serializer::new(String::new());
    for input in node.select(&inputs) {
        if input.attr("disabled").is_some()
            || matches!(input.attr("type"), Some("checkbox" | "radio"))
                && input.attr("checked").is_none()
        {
            continue;
        }
        let name = input.attr("name").ok_or(Error::Protocol)?;
        match name {
            "vpass" => return Err(Error::Restricted),
            "vchep" | "g-recaptcha-response" => return Err(Error::CaptchaRequired),
            _ => {
                fields.append_pair(name, input.attr("value").unwrap_or(""));
            }
        }
    }
    let body = fields.finish();
    if node
        .attr("method")
        .is_some_and(|m| m.eq_ignore_ascii_case("post"))
    {
        Ok((url, Some(body)))
    } else {
        if !body.is_empty() {
            url.set_query(Some(&body));
        }
        Ok((url, None))
    }
}

fn horse_link(b: &str) -> Option<&str> {
    first(
        rx!(r#"http-equiv=["']refresh["']\s+content=["'][0-9]+;\s*url=([^"']+)"#),
        b,
    )
    .or_else(|| {
        first(
            rx!(r#"["']((?:https?://(?:\w+\.)?filehorse\.com)?/download/file/[^"']+)"#),
            b,
        )
    })
    .or_else(|| first(rx!(r#"If it doesn't\s*<a href=["']([^"']+)"#), b))
}

impl Visit<'_> {
    pub(super) fn horse(&mut self, b: &str) -> Result<Option<Url>, Error> {
        if rx!(r">(?:404 Error - )?Page Not Found").is_match(b) {
            return Err(Error::NotFound);
        }
        let title = first(rx!(r"<title>([^<]+)</title>"), b).unwrap_or(&self.link.fid);
        self.info.name = format!("{}.exe", title.trim());
        self.info.size = first(rx!(r#"id=["']btn_file_size["']>\(([^)]+)\)"#), b)
            .or_else(|| first(rx!(r"File size / license:</p><p>([0-9.]+ [a-z]+)"), b))
            .or_else(|| first(rx!(r"Download</span></a><p>\(([^)]+)\) Safe"), b))
            .or_else(|| first(rx!(r#"id=["']sidebar["']>.*?([0-9.]+ [kmg]?b)\b"#), b))
            .and_then(|s| size(s, None));
        if !self.download {
            return Ok(None);
        }
        let (mut url, mut page) = self.page(join(&self.link.url, "download/")?)?;
        if horse_link(&page).is_none() {
            if rx!(r"google\.com/recaptcha/|g-recaptcha").is_match(&page) {
                return Err(Error::CaptchaRequired);
            }
            if page.contains("Download Now") {
                let (action, body) = form(&url, &page, r#"form:has(input[value="Download Now"])"#)?;
                (url, page) = self.request(action, body, HeaderMap::new())?;
            }
        }
        let src = horse_link(&page).ok_or_else(|| {
            if page.contains("download_url") {
                Error::Protocol
            } else {
                Error::Restricted
            }
        })?;
        self.link.url = url;
        self.target(src)
    }

    pub(super) fn disk(&mut self, mut b: String) -> Result<Option<Url>, Error> {
        for _ in 0..10 {
            let Some(path) = first(rx!(r#"window\.location\.href\s*=\s*['"](/[^'"]+)"#), &b) else {
                break;
            };
            (self.link.url, b) = self.page(join(&self.link.url, path)?)?;
        }
        if b.contains("window.location.href=") {
            return Err(Error::RateLimited(None));
        }
        if rx!(r#"<span id=["']file_size["']>\s*</span>|此文件已被(?:用户)?删除"#).is_match(&b)
        {
            return Err(Error::NotFound);
        }
        if let Some(id) = self.link.url.path().strip_prefix("/s/") {
            self.info.id = format!("77file.com://{id}");
        }
        if b.contains("file_pwd") {
            let (action, body) = form(&self.link.url, &b, "form:has(input[name=file_pwd])")?;
            (self.link.url, b) = self.request(action, body, HeaderMap::new())?;
        }
        if let Some(name) = first(rx!(r#"<div class=["']fs-5["'][^>]*>([^<]+)"#), &b) {
            name.clone_into(&mut self.info.name);
        }
        if let Some(raw) = first(rx!(r"文件大小：\s*</b><span[^>]*>([^<]+)"), &b) {
            self.info.size = size(
                &format!("{}b", raw.trim().trim_end_matches(['b', 'B'])),
                None,
            );
        }
        if !self.download {
            return Ok(None);
        }
        if !rx!(r"file_id=[0-9]+|load_down_addr1\('[0-9]+'\)").is_match(&b) {
            return Err(Error::Protocol);
        }
        let url = join(
            &self.link.url,
            &format!(
                "/ajax_new.php??a=1&ctime={}",
                chrono::Utc::now().timestamp_millis()
            ),
        )?;
        let data = self.request(url, None, xhr())?.1;
        if let Some(s) = first(rx!(r#""(?:wtime|waittime)"\s*:\s*"?([0-9]+)"#), &data)
            .and_then(|v| v.parse().ok())
            .filter(|v| *v > 75)
        {
            return Err(wait(s));
        }
        Err(Error::CaptchaRequired)
    }

    pub(super) fn xup(&mut self, b: &str) -> Result<Option<Url>, Error> {
        if b.contains("Datei existiert nicht") {
            return Err(Error::NotFound);
        }
        first(rx!(r"<legend>.*?<[^>]*>Download:\s*([^<]+)"), b)
            .ok_or(Error::Protocol)?
            .clone_into(&mut self.info.name);
        self.info.size = Some(
            first(rx!(r"File Size:\s*([^<]+)</li>"), b)
                .and_then(|s| size(s, None))
                .ok_or(Error::Protocol)?,
        );
        if !self.download {
            return Ok(None);
        }
        let (action, post) = form(&self.link.url, b, "form")?;
        validate(self.link.site, &action)?;
        self.post = post;
        Ok(Some(action))
    }

    pub(super) fn upload(&mut self, b: &str) -> Result<Option<Url>, Error> {
        if rx!(r#"class=["']message_box["']|<h1>\s*پیام سیستم"#).is_match(b) {
            return Err(Error::NotFound);
        }
        if let Some(name) = first(rx!(r"<h1><b>([^<]+)</b></h1>"), b) {
            self.info.name = name.replace("دانلود ", "");
        }
        self.info.size = first(rx!(r"File Size:<br>\s*([^<]+)"), b).and_then(|s| size(s, None));
        if !self.download {
            return Ok(None);
        }
        let filename = first(rx!(r#"'filename'\s*:\s*'([^']+)'"#), b).ok_or(Error::Protocol)?;
        let mut headers = xhr();
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://uupload.ir"),
        );
        headers.insert(header::REFERER, header_value(self.link.url.as_str())?);
        let body = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("filename", filename)
            .finish();
        for _ in 0..2 {
            let (_, page) = self.request(
                join(&self.link.url, "/linkbuild.php")?,
                Some(body.clone()),
                headers.clone(),
            )?;
            if page.trim().is_empty() || rx!(r#"http-equiv=["']refresh"#).is_match(&page) {
                continue;
            }
            let src = first(rx!(r#"(https?://[^/]+/filelink/[^<>"'\s]+)"#), &page)
                .ok_or(Error::Protocol)?;
            return self.target(src);
        }
        Err(Error::Protocol)
    }

    pub(super) fn recorder(&mut self, seconds: u32) -> Result<Option<Url>, Error> {
        if !(1..28800).contains(&seconds) {
            return self.blocked(wait(u64::from(86400 - seconds)));
        }
        let original = self.link.url.clone();
        let (url, r) = self
            .session()
            .send(original.clone(), None, HeaderMap::new(), false)?;
        if !r
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|s| s.contains("html"))
        {
            let r = checked(r)?;
            self.info.size = r
                .headers()
                .get(header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok()?.parse().ok());
            return Ok(Some(original));
        }
        let b = hostweb::read_text(r)?;
        if b.contains("Aufnahme nicht gefunden") {
            return Err(Error::NotFound);
        }
        if !self.download {
            return Ok(None);
        }
        let path = first(rx!(r#"var apilink\s*=\s*"([^"]+)""#), &b).ok_or(Error::Protocol)?;
        let data = parse_json(&self.page(join(&url, path)?)?.1)?;
        if data["filedownloadlink"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
        {
            return Ok(Some(original));
        }
        let refresh = &data["refreshTime"];
        Err(wait(
            refresh
                .as_u64()
                .or_else(|| refresh.as_str()?.parse().ok())
                .unwrap_or(30),
        ))
    }
}
