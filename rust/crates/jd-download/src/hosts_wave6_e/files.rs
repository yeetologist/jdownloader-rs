use super::{
    Error, HeaderMap, HeaderValue, Url, Visit, decode, first, header, header_value, json, rx, size,
    wait,
};
use jd_form::{DocumentParser, method::Method};

pub(super) fn errors(site: &str, url: &Url, s: &str, download: bool) -> Result<(), Error> {
    let offline = match site {
        "yimuhe.com" => s.contains("此文件已被删除"),
        "doodrive.com" => {
            rx!(r"File Not Found|The file has expired|The file was deleted by").is_match(s)
                || s.contains("The file you are trying to download is no longer available")
        }
        "makinamania.net" => {
            url.as_str().contains("descargas-busca=")
                || s.contains("No se ha encontrado el archivo")
        }
        "fanfox.net" => rx!(r"cannot be found|not available yet").is_match(s),
        "sextvx.com" => {
            rx!(r#"This video is no longer available|class=["']not-available"#).is_match(s)
        }
        _ => false,
    };
    if offline {
        return Err(Error::NotFound);
    }
    if let Some(n) =
        first(rx!(r"(?:please )?wait\s+([0-9]+)\s*seconds?"), s).and_then(|n| n.parse().ok())
    {
        return Err(wait(n));
    }
    if rx!(r"premium[- ]only|account required|login required|members only").is_match(s) {
        return Err(Error::AccountRequired);
    }
    if rx!(r"g-recaptcha|recaptcha-submit|h-captcha|cf-turnstile|data-sitekey").is_match(s)
        && (download || site != "doodrive.com")
    {
        return Err(Error::CaptchaRequired);
    }
    Ok(())
}
pub(super) fn meta<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    rx!(r"<meta\b[^>]*>").find_iter(s).find_map(|m| {
        let tag = m.as_str();
        let k = first(rx!(r#"(?:property|name)\s*=\s*["']([^"']+)"#), tag)?;
        if !k.eq_ignore_ascii_case(key) {
            return None;
        }
        first(rx!(r#"content\s*=\s*"([^"]+)"#), tag)
            .or_else(|| first(rx!(r"content\s*=\s*'([^']+)"), tag))
    })
}
impl Visit<'_> {
    pub(super) fn resolve(&mut self) -> Result<Option<Url>, Error> {
        let site = self.link.site;
        let id = self.link.fid.clone();
        match site {
            "likee.video" => return self.likee(),
            "puls4.com" => return self.puls(),
            "coub.com" => return self.coub(),
            "suno.com" if id.replace('-', "").len() != 32 => return Err(Error::NotFound),
            "makinamania.net" if self.link.url.path() == "/index.php" => {
                return Ok(Some(self.link.url.clone()));
            }
            "doodrive.com" => self.cookies.set_domain(site, "cookieconsent", "1"),
            "fanfox.net" => self.cookies.set_domain(
                self.link.url.host_str().ok_or(Error::InvalidUrl)?,
                "isAdult",
                "1",
            ),
            "sextvx.com" if self.link.url.path().starts_with("/embed/") => {
                self.link.url = self.endpoint(&format!("https://www.sextvx.com/en/video/{id}"))?;
            }
            "al4a.com" if self.link.url.path().starts_with("/embed/") => {
                self.link.url = self.endpoint(&format!("https://www.al4a.com/video/-{id}.html"))?;
            }
            _ => {}
        }
        let (url, s) = self.page(self.link.url.clone())?;
        self.link.url = url;
        match site {
            "yimuhe.com" | "studfiles.net" | "doodrive.com" | "up2sha.re" | "makinamania.net" => {
                self.document(&s)
            }
            "fanfox.net" => self.manga(&s),
            "vidyard.com" => self.vidyard(&s),
            _ => self.video(&s),
        }
    }
    fn document(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let id = &self.link.fid;
        let (name, bytes) = match self.link.site {
            "yimuhe.com" => (
                first(rx!(r"\.AddFavorite\('[^']*','([^']+)'"), s),
                first(rx!(r"文件大小：\s*</span>\s*<span[^>]*>([^<]+)"), s),
            ),
            "studfiles.net" => {
                self.info.name = format!("{id}.pdf");
                (
                    first(rx!(r#"var pageTitle\s*=\s*"([^"]+)"#), s)
                        .or_else(|| meta(s, "og:title")),
                    first(rx!(r"Размер\s*:\s*</span>\s*<div[^>]*>([^<]+)"), s),
                )
            }
            "doodrive.com" => (
                first(rx!(r#"<h1[^>]*uk-text-truncate[^>]*>([^<]+)"#), s)
                    .or_else(|| first(rx!(r"Name:\s*</strong>\s*<span[^>]*>([^<]+)"), s))
                    .or_else(|| first(rx!(r"\[url\s*=[^\]]+\](.*?)\[/url\]"), s)),
                first(rx!(r"Download\s*\(([^)]+)\)"), s)
                    .or_else(|| first(rx!(r"File size:\s*</strong>\s*<span[^>]*>([^<]+)"), s)),
            ),
            "up2sha.re" => (
                meta(s, "twitter:title")
                    .or_else(|| first(rx!(r#"data-toggle=["']truncate["'][^>]*>([^<]+)"#), s)),
                first(rx!(r"Size\s*</td>\s*<td>\s*<span>([^<]+)"), s),
            ),
            _ => (meta(s, "og:title"), first(rx!(r"Tama.o\s*:\s*([^<]+)"), s)),
        };
        if let Some(name) = name {
            name.trim().clone_into(&mut self.info.name);
            if self.link.site == "up2sha.re"
                && let Some(ext) = first(rx!(r"Extension\s*</td>\s*<td>\s*\.?([a-z0-9]+)"), s)
            {
                self.named(name, &format!(".{}", ext.to_ascii_lowercase()));
            }
        }
        self.info.size =
            bytes.and_then(|v| size(&v.replace("Mб", "MB").replace("Мб", "MB"), Some(true)));
        if !self.download {
            return Ok(None);
        }
        self.document_download(s)
    }
    fn document_download(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let id = &self.link.fid;
        match self.link.site {
            "yimuhe.com" => {
                let (_, page) = self.page(self.endpoint(&format!("/down-{id}.html"))?)?;
                if page.contains("down_file(") || page.contains("n_downcode.php") {
                    return Err(Error::CaptchaRequired);
                }
                self.target(
                    first(rx!(r#"(https://[^"'<>\s]+/downfile/[^"'<>\s]+)"#), &page)
                        .ok_or(Error::Protocol)?,
                )
            }
            "studfiles.net" => {
                let path = format!(
                    "https://studfiles.net/api/files.json.php?method=checkDownloadStatus&file_id={id}"
                );
                let (_, page) = self.page(self.endpoint(&path)?)?;
                self.target(
                    json(&page)?["download_url"]
                        .as_str()
                        .ok_or(Error::Protocol)?,
                )
            }
            "up2sha.re" => {
                let next;
                let page = if let Some(path) =
                    first(rx!(r#"(/files/[^/"']+/download\?token=[^"']+)"#), s)
                {
                    (_, next) = self.page(self.endpoint(&decode(path))?)?;
                    &next
                } else {
                    s
                };
                self.target(
                    first(rx!(r#"(/files/[^/"']+/download/send[^"']*)"#), page)
                        .ok_or(Error::Protocol)?,
                )
            }
            "doodrive.com" => self.doodrive(s.to_owned()),
            _ => self.target(
                first(rx!(r#"javascript:download\(['"](https?://[^"']+)"#), s)
                    .or_else(|| {
                        first(
                            rx!(r#"(https?://machines\.[^/]+/descargas/descarga\.php\?id=[^'"]+)"#),
                            s,
                        )
                    })
                    .ok_or(Error::AccountRequired)?,
            ),
        }
    }
    fn doodrive(&mut self, mut s: String) -> Result<Option<Url>, Error> {
        let parser = DocumentParser::new().map_err(|_| Error::Protocol)?;
        for key in ["f", "data", "CSRFToken", "CSRFToken", "direct-downloader"] {
            let Some(form) = parser
                .forms(&s)
                .map_err(|_| Error::Protocol)?
                .into_iter()
                .find(|f| {
                    if key == "direct-downloader" {
                        f.action.as_deref().is_some_and(|v| v.ends_with(key))
                    } else {
                        f.fields.iter().any(|i| i.field.key.as_deref() == Some(key))
                    }
                })
            else {
                if matches!(key, "f" | "data") {
                    return Err(Error::Protocol);
                }
                continue;
            };
            let mut url = self.endpoint(form.action.as_deref().unwrap_or(""))?;
            if url.origin() != self.link.url.origin() {
                return Err(Error::InvalidUrl);
            }
            let mut data = url::form_urlencoded::Serializer::new(String::new());
            for i in form.fields {
                let f = i.field;
                if let Some(k) = f.key
                    && (!f.disabled || k == "verify")
                {
                    data.append_pair(&field_text(&k), &field_text(&f.value.unwrap_or_default()));
                }
            }
            let mut h = HeaderMap::new();
            h.insert(header::REFERER, header_value(self.link.url.as_str())?);
            let body = if form.method == Method::Get {
                url.set_query(Some(&data.finish()));
                None
            } else {
                h.insert(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static(jd_form::method::DEFAULT_ENCODING),
                );
                Some(data.finish())
            };
            (self.link.url, s) = self.request(url, body, h)?;
        }
        self.target(first(rx!(r#"(https://[^/"'\s]+/d/[^"'\s]+)"#), &s).ok_or(Error::Protocol)?)
    }
}
fn field_text(s: &str) -> String {
    decode(&percent_encoding::percent_decode_str(&s.replace('+', " ")).decode_utf8_lossy())
}
