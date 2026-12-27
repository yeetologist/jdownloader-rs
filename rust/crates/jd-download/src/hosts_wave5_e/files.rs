use super::{
    Error, HeaderMap, HeaderValue, Url, Visit, decode, first, header, header_value, json, rx,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use jd_form::{DocumentParser, ParsedForm, method::Method};

pub(super) fn base64(s: &str) -> Result<String, Error> {
    String::from_utf8(STANDARD.decode(s).map_err(|_| Error::Protocol)?).map_err(|_| Error::Protocol)
}

fn field_text(s: &str) -> String {
    decode(&percent_encoding::percent_decode_str(&s.replace('+', " ")).decode_utf8_lossy())
}

fn form(s: &str, pattern: &str) -> Result<ParsedForm, Error> {
    DocumentParser::new()
        .map_err(|_| Error::Protocol)?
        .forms(s)
        .map_err(|_| Error::Protocol)?
        .into_iter()
        .find(|f| f.html.contains(pattern))
        .ok_or(Error::Protocol)
}
impl Visit<'_> {
    fn submission(
        &self,
        f: ParsedForm,
        extra: &[(&str, &str)],
    ) -> Result<(Url, Option<String>), Error> {
        let mut u = self
            .link
            .url
            .join(f.action.as_deref().unwrap_or(""))
            .map_err(|_| Error::Protocol)?;
        if u.origin() != self.link.url.origin() {
            return Err(Error::InvalidUrl);
        }
        let mut data = url::form_urlencoded::Serializer::new(String::new());
        for input in f.fields {
            let field = input.field;
            if let Some(k) = field.key
                && !field.disabled
                && !extra.iter().any(|(key, _)| *key == k)
            {
                data.append_pair(
                    &field_text(&k),
                    &field_text(&field.value.unwrap_or_default()),
                );
            }
        }
        let body = data.extend_pairs(extra.iter().copied()).finish();
        if f.method == Method::Get {
            if !body.is_empty() {
                u.set_query(Some(&body));
            }
            Ok((u, None))
        } else {
            Ok((u, Some(body)))
        }
    }
    fn submit(&mut self, u: Url, body: Option<String>, xhr: bool) -> Result<String, Error> {
        let mut h = HeaderMap::new();
        h.insert(header::REFERER, header_value(self.link.url.as_str())?);
        if body.is_some() {
            h.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static(jd_form::method::DEFAULT_ENCODING),
            );
        }
        if xhr {
            h.insert(
                "x-requested-with",
                HeaderValue::from_static("XMLHttpRequest"),
            );
        }
        let (url, s) = self.request(u, body, h)?;
        self.link.url = url;
        Ok(s)
    }
    pub(super) fn interactive(&mut self, s: &str) -> Result<Option<Url>, Error> {
        match self.link.site {
            "cehennempass.pw" => self.cehennem(s),
            "cnet.com" => self.cnet(s),
            "fstore.biz" => {
                let c = rx!(r"<title>\s*Download File ([^<]+?)\s*\(([0-9][^)]+)\)\s*</title>")
                    .captures(s)
                    .ok_or(Error::Protocol)?;
                self.metadata(c.get(1).map(|m| m.as_str()), c.get(2).map(|m| m.as_str()));
                if !self.download {
                    return Ok(None);
                }
                let args =
                    first(rx!(r"file_download\(([^)]+)\)"), s).ok_or(Error::CaptchaRequired)?;
                let token = args
                    .rsplit(',')
                    .next()
                    .ok_or(Error::Protocol)?
                    .trim()
                    .trim_matches(['\'', '"']);
                let body =
                    url::form_urlencoded::Serializer::new(String::from("type=file_download&ref="))
                        .append_pair("token", token)
                        .finish();
                let reply = self.submit(self.link.url.clone(), Some(body), true)?;
                self.target(json(&reply)?["msg"].as_str().ok_or(Error::Protocol)?)
            }
            "girlshare.ro" => {
                self.metadata(
                    first(rx!(r#"title\s*=\s*"([^"]+)";"#), s)
                        .or_else(|| first(rx!(r"<title>GirlShare - Download ([^<]+)"), s)),
                    first(rx!(r"</h3>\s*<br>([^,]+),"), s),
                );
                if !self.download {
                    return Ok(None);
                }
                if let Ok(f) = form(s, "fpa/") {
                    let value = f
                        .fields
                        .into_iter()
                        .find(|i| i.field.key.as_deref() == Some("url"))
                        .and_then(|i| i.field.value)
                        .ok_or(Error::Protocol)?;
                    return self.target(&base64(&field_text(&value))?);
                }
                let (url, post) = self.submission(form(s, "")?, &[("x", "50"), ("y", "12")])?;
                self.post = post;
                Ok(Some(url))
            }
            "hostuje.net" => {
                self.metadata(
                    first(rx!(r#"name=["']name["']\s+value=["']([^"']+)"#), s),
                    first(rx!(r"Rozmiar\s*:\s*</b>\s*([^<]+)"), s),
                );
                if !self.download {
                    return Ok(None);
                }
                let f = form(s, "file.php")?;
                if rx!(r"recaptcha").is_match(&f.html) {
                    return Err(Error::CaptchaRequired);
                }
                let (url, post) = self.submission(f, &[])?;
                self.post = post;
                Ok(Some(url))
            }
            _ => Err(Error::InvalidUrl),
        }
    }
    fn cehennem(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let mut text = s.to_owned();
        if rx!(r#"name=["']password["']"#).is_match(s) {
            let Some(pw) = first(rx!(r"ndirme şifresi:\s*<strong>([^<]+)"), s) else {
                return self.blocked(Error::Restricted);
            };
            let (u, b) = self.submission(form(s, "password")?, &[("password", &decode(pw))])?;
            text = self.submit(u, b, false)?;
            if rx!(r#"name=["']password["']"#).is_match(&text) {
                return Err(Error::Restricted);
            }
        }
        self.metadata(
            first(rx!(r"<h[45][^>]*>([^<]+)"), &text),
            first(rx!(r"(?:[0-9]+p \(|Boyut:\s*)([^)<]+)"), &text),
        );
        if !self.download {
            return Ok(None);
        }
        if let Some(link) = first(rx!(r#"(/download-redirect/[^<>"'\s]+)"#), &text) {
            return self.target(link);
        }
        let q = first(rx!(r#"data-quality=["']([^"']+)"#), &text).ok_or(Error::Protocol)?;
        let b = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("video_id", &self.link.fid)
            .append_pair("selected_quality", q)
            .finish();
        let reply = self.submit(
            self.link
                .url
                .join("/process_quality_selection.php")
                .map_err(|_| Error::Protocol)?,
            Some(b),
            false,
        )?;
        self.target(
            json(&reply)?["download_link"]
                .as_str()
                .ok_or(Error::Protocol)?,
        )
    }
    fn cnet(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let (a, b) = self
            .link
            .url
            .path()
            .trim_start_matches('/')
            .split_once('/')
            .ok_or(Error::Protocol)?;
        let (b, _) = b.rsplit_once('-').ok_or(Error::Protocol)?;
        self.info.name = format!(
            "{} - {}",
            a.replace('-', " ").trim(),
            b.replace('-', " ").trim()
        );
        if !self.download {
            return Ok(None);
        }
        let mut text = s.to_owned();
        if let Some(path) = first(rx!(r#"(/download/[^/"']+/[\w-]+\.html)["']"#), s) {
            (self.link.url, text) =
                self.page(self.link.url.join(path).map_err(|_| Error::Protocol)?)?;
        }
        let internal = first(
            rx!(r#"["']([^"'<>\s]*internalDownload[^"'<>\s]*)["']"#),
            &text,
        )
        .ok_or(Error::Unsupported)?;
        (self.link.url, text) = self.page(self.target(internal)?.ok_or(Error::Protocol)?)?;
        let token = rx!(r#"["']([^"'<>\s]*(?:internalDownload|download-launch)[^"'<>\s]*)["']"#)
            .captures_iter(&text)
            .filter_map(|c| c.get(1))
            .find(|m| m.as_str().contains("token="))
            .ok_or(Error::Protocol)?;
        self.target(token.as_str())
    }
}
