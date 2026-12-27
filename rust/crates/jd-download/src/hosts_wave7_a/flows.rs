use super::{
    Error, HeaderMap, HeaderValue, Response, Url, Value, Visit, first, header, header_value, json,
    on_domain, pages, parse_json, rx, size, string, wait,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use scraper::{Html, Selector};
use url::form_urlencoded::Serializer;

fn field(v: &Value, key: &str) -> Result<String, Error> {
    let value = &v[key];
    if value.is_number() {
        Ok(value.to_string())
    } else {
        string(value).map(str::to_owned)
    }
}
fn find_field(v: &Value, key: &str) -> Option<String> {
    if let Ok(value) = field(v, key) {
        return Some(value);
    }
    match v {
        Value::Array(a) => a.iter().find_map(|item| find_field(item, key)),
        Value::Object(m) => m.values().find_map(|item| find_field(item, key)),
        _ => None,
    }
}
impl Visit<'_> {
    fn post(&mut self, path: &str, body: String, json_body: bool) -> Result<Value, Error> {
        let mut headers = self.xhr()?;
        if json_body {
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
        }
        let (_, r) = self.request(self.join(path)?, Some(body), headers)?;
        parse_json(&pages::text(r)?)
    }
    pub(super) fn icloud(&mut self, folder: &str) -> Result<Option<Url>, Error> {
        let (guid, checksum) = self.link.fid.split_once('_').ok_or(Error::InvalidUrl)?;
        let checksum = checksum.to_owned();
        let body = json!({"photoGuids":[guid],"derivatives":{(guid):[checksum]}}).to_string();
        let mut host = "p43-sharedstreams.icloud.com".to_owned();
        for _ in 0..2 {
            let data = self.post(
                &format!("https://{host}/{folder}/sharedstreams/webasseturls"),
                body.clone(),
                true,
            )?;
            if let Some(next) = data["X-Apple-MMe-Host"].as_str() {
                if !on_domain(next, "icloud.com") || !rx!(r"^[a-z0-9.-]+$").is_match(next) {
                    return Err(Error::InvalidUrl);
                }
                next.clone_into(&mut host);
                continue;
            }
            let item = &data["items"][&checksum];
            let url = self.join(&format!(
                "https://{}{}",
                string(&item["url_location"])?,
                string(&item["url_path"])?
            ))?;
            return self.probe(url);
        }
        Err(Error::Protocol)
    }
    pub(super) fn share_query(&mut self, url: &Url) {
        for (k, v) in url.query_pairs() {
            match k.as_ref() {
                "drives.fileName" => self.info.name = v.into_owned(),
                "drives.fileSize" => self.info.size = v.parse().ok().filter(|n| *n > 0),
                _ => {}
            }
        }
    }
    pub(super) fn share(&mut self) -> Result<Option<Url>, Error> {
        let fid = self.link.fid.to_ascii_lowercase();
        let v = self.post(
            "https://multcloud.com/action/share!getRootDirectory",
            format!("shareId={fid}&sharePwd="),
            false,
        )?;
        let Some(name) = find_field(&v, "name") else {
            return Err(Error::NotFound);
        };
        self.info.name = name;
        if !self.download {
            return Ok(None);
        }
        let mut u = self.join("https://multcloud.com/action/share!downloadShare")?;
        for key in ["cloudType", "tokenId", "fileId"] {
            u.query_pairs_mut().append_pair(
                &format!("drives.{key}"),
                &find_field(&v, key).ok_or(Error::Protocol)?,
            );
        }
        u.query_pairs_mut()
            .append_pair("drives.fileName", &self.info.name)
            .append_pair("drives.fileSize", "0")
            .append_pair("shareId", &fid);
        Ok(Some(u))
    }
    pub(super) fn doci(&mut self, s: &str) -> Result<Option<Url>, Error> {
        self.info.name = first(rx!(r#"<section>\s*<h1>([^<]+)"#), s).map_or_else(
            || format!("{}.pdf", self.link.fid.replace('/', "_")),
            str::to_owned,
        );
        self.info.size = first(rx!(r"Rozmiar\s*:\s*</td>\s*<td>\s*([^<]+)"), s)
            .and_then(|n| size(n, Some(true)));
        let fid = first(rx!(r#"data-file-id=["']?(\d+)"#), s)
            .or_else(|| first(rx!(r#"data-item-id=["'](\d+)"#), s))
            .or_else(|| first(rx!(r"stream\.[^/]+/pdf/(\d+)"), s));
        if let Some(id) = fid {
            self.info.id = format!("docipl://{id}");
        }
        if !self.download {
            return Ok(None);
        }
        let id = fid
            .ok_or(Error::Protocol)?
            .parse::<u64>()
            .map_err(|_| Error::Protocol)?;
        let body = json!({
            "code":"","download_from_dir":0,"file_id":id,"item_id":id,
            "item_type":1,"menu_visible":0,"no_headers":1
        });
        let data = self.post("/download/payment_info", body.to_string(), true)?;
        if data["success"] == false {
            return Err(Error::AccountRequired);
        }
        let item = &data["response"]["download_data"];
        self.target(&format!(
            "{}{id}/{}",
            string(&item["download_url"])?,
            field(item, "time")?
        ))
    }
    pub(super) fn game(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let id = first(rx!(r"/single/(\d+)/"), self.link.url.path())
            .ok_or(Error::NotFound)?
            .to_owned();
        let title = first(
            rx!(r#"<div class="clear"></div>\s*</div>\s*<h2>([^<]+)"#),
            s,
        )
        .or_else(|| first(rx!(r"<title>([^<]+?)(?: zum Download)?</title>"), s));
        self.info.name = title.map_or_else(
            || format!("{}.rar", self.link.fid),
            |t| format!("{t}_{id}.rar"),
        );
        self.info.size = first(rx!(r#"(?:Downloadgröße:|addon-info-right">)\s*([^<]+)"#), s)
            .and_then(|n| size(n, Some(true)));
        if !self.download {
            return Ok(None);
        }
        let kind = first(rx!(r"dlType\s*=\s*'([^']+)'"), s).ok_or(Error::Protocol)?;
        let game = first(rx!(r"gameId\s*=\s*'(\d+)'"), s).ok_or(Error::Protocol)?;
        let short = first(rx!(r"gameShort\s*=\s*'([^']+)'"), s).ok_or(Error::Protocol)?;
        let values = self.post("/includes/ajax/getDlValues.php", String::new(), false)?;
        let number = |key| {
            field(&values, key)?
                .parse::<i32>()
                .map_err(|_| Error::Protocol)
        };
        let (a, b) = (number("value1")?, number("value2")?);
        let answer = match string(&values["arithmethicSign"])? {
            "+" => a.checked_add(b),
            "-" => a.checked_sub(b),
            _ => None,
        }
        .ok_or(Error::Protocol)?;
        let result = self.post(
            "/includes/ajax/checkUserInput.php",
            format!(r#"params={{"val1":{a},"val2":{b},"result":"{answer}"}}"#),
            false,
        )?;
        let ticket = field(&result, "ticket").map_err(|_| wait(60))?;
        let mut u = self.join("https://games.reveur.de/Download.php")?;
        u.query_pairs_mut().extend_pairs([
            ("intDlId", id.as_str()),
            ("strDlType", kind),
            ("strFileType", "zip"),
            ("intGameId", game),
            ("strGameShort", short),
            ("strTicket", &ticket),
        ]);
        Ok(Some(u))
    }
    fn form(
        &mut self,
        page: &Url,
        s: &str,
        selector: &str,
        media: Option<&str>,
    ) -> Result<(Url, Response), Error> {
        let doc = Html::parse_document(s);
        let selector = Selector::parse(selector).map_err(|_| Error::Protocol)?;
        let form = doc.select(&selector).next().ok_or(Error::Protocol)?;
        let mut action = page
            .join(form.attr("action").unwrap_or(""))
            .map_err(|_| Error::InvalidUrl)?;
        if action.origin() != page.origin() {
            return Err(Error::InvalidUrl);
        }
        let mut params = Serializer::new(String::new());
        for el in form.select(&Selector::parse("input[name]").map_err(|_| Error::Protocol)?) {
            if let Some(name) = el.attr("name")
                && !(name == "mediaId" && media.is_some())
                && el.attr("disabled").is_none()
                && !matches!(el.attr("type"), Some("button" | "submit" | "file"))
            {
                params.append_pair(name, el.attr("value").unwrap_or(""));
            }
        }
        let mut headers = HeaderMap::new();
        headers.insert(header::REFERER, header_value(page.as_str())?);
        if let Some(id) = media {
            if action.as_str().ends_with('/') {
                action.set_query(Some("download"));
            }
            params.append_pair("mediaId", id);
            headers.insert(header::ACCEPT, HeaderValue::from_static("application/json"));
        }
        let body = params.finish();
        if form
            .attr("method")
            .is_some_and(|m| m.eq_ignore_ascii_case("get"))
        {
            action
                .query_pairs_mut()
                .extend_pairs(url::form_urlencoded::parse(body.as_bytes()));
            self.request(action, None, headers)
        } else {
            self.request(action, Some(body), headers)
        }
    }
    pub(super) fn maps(&mut self, page: &Url, s: &str) -> Result<Option<Url>, Error> {
        if let Some(name) = first(rx!(r#"<p title="([^"]+)""#), s) {
            name.clone_into(&mut self.info.name);
        }
        self.info.size =
            first(rx!(r"\d{4}\s*</time>\s*\(([^)]+)"), s).and_then(|n| size(n, Some(true)));
        if !self.download {
            return Ok(None);
        }
        let (url, r) = self.form(page, s, "form[action*='/downloads/download']", None)?;
        self.metadata(&url, r)
    }
    pub(super) fn roms(&mut self, page: &Url, s: &str) -> Result<Option<Url>, Error> {
        let title = first(rx!(r#""name"\s*:\s*"([^"]+)""#), s);
        let length = first(rx!(r#""fileSize"\s*:\s*"?([\d., ]+[a-z]*)"#), s);
        if title.is_none() && length.is_none() && !s.contains("\"@type\"") {
            return Err(Error::NotFound);
        }
        self.info.name = pages::extension(title.unwrap_or(&self.link.fid), "zip");
        self.info.size = length.and_then(|n| size(n, Some(true)));
        if !self.download {
            return Ok(None);
        }
        let media = first(rx!(r#"(?:dlid|data-media-id)="(\d+)""#), s).ok_or(Error::Protocol)?;
        let (_, r) = self.form(page, s, "form#download-form", Some(media))?;
        let value = parse_json(&pages::text(r)?)?;
        self.target(string(&value["downloadUrl"])?)
    }
    pub(super) fn mega(&mut self, page: &Url, s: &str) -> Result<Option<Url>, Error> {
        let name = first(rx!(r#"title="Download ([^"]+) now""#), s)
            .or_else(|| first(rx!(r#"class="title page-title">Download ([^<]+)"#), s));
        self.info.name = name.map_or_else(
            || format!("{}.zip", self.link.fid.replace('/', "_")),
            str::to_owned,
        );
        self.info.size =
            first(rx!(r"File size\s*</dt><dd>([^<]+)"), s).and_then(|n| size(n, Some(true)));
        if !self.download {
            return Ok(None);
        }
        let (page, s) = if page.path().starts_with("/download/") {
            (page.clone(), s.to_owned())
        } else {
            let path = first(rx!(r#"((?:download|get)/[^<>"']+)"#), s).ok_or(Error::Protocol)?;
            let (end, r) = self.request(self.join(&format!("/{path}"))?, None, HeaderMap::new())?;
            if !r
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.contains("html"))
            {
                return self.metadata(&end, r);
            }
            (end, pages::text(r)?)
        };
        if s.contains("recaptcha") {
            return Err(Error::CaptchaRequired);
        }
        let (_, r) = self.form(&page, &s, "form#megagames-download-form", None)?;
        let s = pages::text(r)?;
        let from = first(rx!(r#"from="([^"]+)""#), &s).ok_or(Error::Protocol)?;
        let base = String::from_utf8(STANDARD.decode(from).map_err(|_| Error::Protocol)?)
            .map_err(|_| Error::Protocol)?;
        let req = first(rx!(r#"req="([^"]+)""#), &s).ok_or(Error::Protocol)?;
        let req = if rx!(r"%[0-9a-f]{2}").is_match(req) {
            req.to_owned()
        } else {
            url::form_urlencoded::byte_serialize(req.as_bytes())
                .collect::<String>()
                .replace('+', "%20")
        };
        self.target(&format!("{base}{req}"))
    }
}
