use super::{
    Error, HeaderMap, HeaderValue, Url, Value, Visit, checked, first, header, hostweb, number,
    parse_json, restrictions, rx, size, string, wait,
};
use base64::{Engine, engine::general_purpose::STANDARD};

impl Visit<'_> {
    pub(super) fn locate(&mut self) -> Result<Option<Url>, Error> {
        let mut u = self.link.url.clone();
        match self.link.site {
            "parteeey.de" => return Err(Error::AccountRequired),
            "degoo.com" => return self.degoo(),
            "simfileshare.net" => return self.sim(),
            "wsj.com" => return self.wsj(),
            "aporntv.com" if u.path().starts_with("/embed/") => {
                u = Url::parse(&format!(
                    "https://aporntv.com/video/-{}.html",
                    self.link.fid
                ))
                .map_err(|_| Error::InvalidUrl)?;
            }
            _ => (),
        }
        let (url, p) = self.page(u)?;
        self.link.url = url;
        match self.link.site {
            "researchgate.net" => self.research(&p),
            "rosefile.net" => self.rose(&p),
            "datpiff.com" => self.datpiff(&p),
            "ak.sv" => self.akwam(&p),
            "zmags.com" => self.zmags(&p),
            "uptoearn.xyz" => self.uptoearn(&p),
            "uploadfile.pl" => self.upload(&p),
            _ => self.video(&p),
        }
    }

    fn degoo(&mut self) -> Result<Option<Url>, Error> {
        let (folder, id) = self.link.fid.rsplit_once('_').ok_or(Error::InvalidUrl)?;
        let body = serde_json::json!({"HashValue":folder,"FileID":id}).to_string();
        let mut h = HeaderMap::new();
        h.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        let u = Url::parse("https://rest-api.degoo.com/overlay").map_err(|_| Error::InvalidUrl)?;
        let data = parse_json(&self.request(u, Some(body), h)?.1)?;
        if let Ok(name) = string(&data["Name"]) {
            name.clone_into(&mut self.info.name);
        }
        self.info.size = number(&data["Size"]).filter(|n| *n > 0);
        if let Ok(src) = string(&data["URL"]) {
            return self.target(src);
        }
        if !self.download {
            return Ok(None);
        }
        let bytes = STANDARD
            .decode(string(&data["Data"])?)
            .map_err(|_| Error::Protocol)?;
        if self.info.size.is_some_and(|n| n != bytes.len() as u64) {
            return Err(Error::Protocol);
        }
        self.info.size = Some(bytes.len() as u64);
        self.inline = Some(bytes);
        Ok(Some(self.link.url.clone()))
    }

    fn sim(&mut self) -> Result<Option<Url>, Error> {
        let (u, r) = self.response(self.link.url.clone(), None, HeaderMap::new())?;
        let hdr = r.headers();
        let disposition = hdr
            .get(header::CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok());
        if disposition.is_some()
            || hdr
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|m| !rx!(r"html|json|text/plain").is_match(m))
        {
            if let Some(n) = disposition
                .and_then(|d| first(rx!(r#"filename\*?=(?:UTF-8''|")?([^";]+)"#), d))
                .and_then(hostweb::text::url_name)
            {
                self.info.name = n;
            }
            self.info.size = hdr
                .get(header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok()?.parse().ok());
            checked(r)?;
            return Ok(Some(u));
        }
        let p = hostweb::read_text(r)?;
        restrictions(&p)?;
        if p.contains("couldn't find that file") {
            return Err(Error::NotFound);
        }
        let c = rx!(r"<h3[^>]*>\s*(.*?)\s*\(([^()]+)\)\s*<")
            .captures(&p)
            .ok_or(Error::Protocol)?;
        c[1].clone_into(&mut self.info.name);
        self.info.size = size(&c[2], Some(true));
        Ok(Some(self.link.url.clone()))
    }

    fn research(&mut self, p: &str) -> Result<Option<Url>, Error> {
        if self.link.url.as_str().len() <= 60 {
            return Err(Error::NotFound);
        }
        let figure = self.link.url.path().starts_with("/figure/");
        let data = p
            .split_once("createInitialWidget(")
            .and_then(|(_, s)| {
                serde_json::Deserializer::from_str(s)
                    .into_iter::<Value>()
                    .next()?
                    .ok()
            })
            .unwrap_or_default();
        let src = if figure {
            first(rx!(r#"og:image["']\s+content\s*=\s*["']([^"']+)"#), p)
        } else {
            data["downloadLink"].as_str().or_else(||first(rx!(r#"(?:citation_pdf_url["']\s+content|js-lite-click["']\s+href)\s*=\s*["']([^"']+)"#),p))
        };
        if src.is_none() && p.contains("=su_requestFulltext") {
            return Err(Error::NotFound);
        }
        let ext = src
            .and_then(|s| first(rx!(r"\.([a-z0-9]{2,5})(?:\?|$)"), s))
            .unwrap_or(if figure { "jpg" } else { "zip" });
        let fallback = self.link.fid.replace('-', " ");
        let title=data["fileName"].as_str().or_else(||first(rx!(r"<title>\s*(.*?)(?:\s*\(PDF Download Available\)|\s*\|\s*Download Scientific Diagram)?\s*</title>"),p)).unwrap_or(&fallback);
        self.name_ext(title, ext);
        self.info.size = number(&data["fileSize"]).or_else(|| {
            data["fileSize"]
                .as_str()
                .or_else(|| {
                    first(
                        rx!(r"ile-list-item__meta-data-item[^>]*><span[^>]*>([^<]+)"),
                        p,
                    )
                })
                .and_then(|s| size(s, Some(true)))
        });
        src.map_or_else(|| self.blocked(Error::Protocol), |s| self.target(s))
    }

    fn zmags(&mut self, p: &str) -> Result<Option<Url>, Error> {
        if rx!(r"Publication not found|publication you are trying to view does not exist|Please check the URL and re-enter").is_match(p){return Err(Error::NotFound)}
        let title = first(rx!(r#"(?:og:)?title["']\s+content=["']([^"']+)"#), p)
            .or_else(|| first(rx!(r"<title>(.*?)</title>"), p))
            .ok_or(Error::Protocol)?;
        self.name_ext(title, "pdf");
        self.post = Some(format!("publicationID={}&selectedPages=all", self.link.fid));
        self.target("https://viewer.zmags.com/services/DownloadPDF")
    }

    fn akwam(&mut self, p: &str) -> Result<Option<Url>, Error> {
        if !self.link.url.as_str().contains(&self.link.fid) {
            return Err(Error::NotFound);
        }
        if let Some(n) = first(rx!(r#"sub_download_title["']>\s*<h1>([^<]+)"#), p)
            .or_else(|| first(rx!(r"download class=[^>]+>([^<]+)"), p))
        {
            n.clone_into(&mut self.info.name);
        }
        if !self.download {
            return Ok(None);
        }
        if let Some(src) = first(rx!(r#"btn-loader["']>\s*<a href=["']([^"']+)"#), p) {
            return self.target(src);
        }
        let (_, response) = self.request(self.link.url.clone(), Some(String::new()), ajax())?;
        if response.contains("text-danger") {
            return Err(Error::RateLimited(None));
        }
        self.target(string(&parse_json(&response)?["direct_link"])?)
    }

    fn rose(&mut self, p: &str) -> Result<Option<Url>, Error> {
        if rx!(r"404 File does not exist|The file has been deleted|No file for this condition was found").is_match(p){return Err(Error::NotFound)}
        if let Some(n) = first(rx!(r"<title>\s*(.*?)\s*-\s*RoseFile\s*</title>"), p)
            .or_else(|| first(rx!(r"<h3>([^<]+)"), p))
            .or_else(|| first(rx!(r"/([^/]+)\.html$"), self.link.url.path()))
        {
            n.clone_into(&mut self.info.name);
        }
        self.info.size = first(rx!(r#"class=["']h4["']>([^<]+)"#), p)
            .and_then(|v| size(&format!("{v}b"), Some(true)));
        if !self.download {
            return Ok(None);
        }
        if !rx!(r"add_(?:ref|coun)\([0-9]+\)").is_match(p) {
            return Err(Error::Protocol);
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| Error::Protocol)?
            .as_millis();
        let u = self
            .link
            .url
            .join(&format!("/ajax.php?action=load_time&ctime={now}"))
            .map_err(|_| Error::InvalidUrl)?;
        let (_, data) = self.request(u, None, ajax())?;
        let seconds = number(&parse_json(&data)?["waittime_s"]).ok_or(Error::Protocol)?;
        Err(if seconds > 300 {
            wait(seconds)
        } else {
            Error::CaptchaRequired
        })
    }

    fn upload(&mut self, p: &str) -> Result<Option<Url>, Error> {
        if rx!(r#"class=["']error["']|Nie ma takiej podstrony w serwisie"#).is_match(p) {
            return Err(Error::NotFound);
        }
        if let Some(n) = first(rx!(r#"og:title["'] content=["']([^"']+)"#), p)
            .or_else(|| first(rx!(r"<h2>([^<]+)"), p))
        {
            n.clone_into(&mut self.info.name);
        }
        self.info.size = first(
            rx!(r"(?:Rozmiar pliku|File size)\s*:\s*</(?:td|div)>\s*<[^>]+>([^<]+)"),
            p,
        )
        .and_then(|v| size(v, Some(true)));
        if !self.download {
            return Ok(None);
        }
        if let Some((u, b)) = self.form(p, "down_id")? {
            self.link.url = self.request(u, b, HeaderMap::new())?.0;
        }
        self.target(&self.link.url.as_str().replace("/pokaz/", "/pobierz/"))
    }

    fn uptoearn(&mut self, p: &str) -> Result<Option<Url>, Error> {
        if let Some(n) = first(rx!(r#"text-break h3["'][^>]*>([^<]+)"#), p) {
            n.clone_into(&mut self.info.name);
        }
        self.info.size =
            first(rx!(r"Size\s*:\s*</span>([^<]+)"), p).and_then(|v| size(v, Some(true)));
        if !self.download {
            return Ok(None);
        }
        let (u, b) = self.form(p, "method")?.ok_or(Error::Protocol)?;
        let (_, second) = self.request(u, b, HeaderMap::new())?;
        if second.contains("<form") {
            return Err(Error::Unsupported);
        }
        Err(Error::Protocol)
    }

    fn datpiff(&mut self, p: &str) -> Result<Option<Url>, Error> {
        if rx!(r"A zip file has not yet been generated|Mixtape Not Found|has been removed<")
            .is_match(p)
        {
            return Err(Error::NotFound);
        }
        let track = rx!(r"^pop-download-track\.php\?id=\d+$").is_match(&self.link.fid);
        let title = first(rx!(r"Download (?:Track|Mixtape)<em>([^<]+)"), p)
            .or_else(|| first(rx!(r"<title>Download Mixtape &quot;(.*?)&quot;"), p))
            .or_else(|| first(rx!(r#"(?:name="title" content=")([^"]+)"#), p))
            .or_else(|| first(rx!(r"<title>(.*?) - Mixtapes @ DatPiff.com"), p))
            .or_else(|| self.link.fid.strip_suffix(".html"))
            .ok_or(Error::NotFound)?
            .to_owned();
        self.name_ext(&title, if track { "mp3" } else { "zip" });
        if !self.download {
            return Ok(None);
        }
        if rx!(
            r"uploader has disabled downloads|Download Unavailable|commercially-available content"
        )
        .is_match(p)
        {
            return Err(Error::Restricted);
        }
        if track {
            return Err(Error::CaptchaRequired);
        }
        if p.contains("uploader is currently making changes") {
            return Err(wait(10800));
        }
        let mut page = p.to_owned();
        if !rx!(r"^pop-mixtape-download\.php\?id=mb\d+$").is_match(&self.link.fid) {
            let id = first(rx!(r#"openDownload\(\s*['"]([a-z0-9]+)"#), p)
                .ok_or(Error::RateLimited(None))?;
            let u = self
                .link
                .url
                .join(&format!("/pop-mixtape-download.php?id={id}"))
                .map_err(|_| Error::InvalidUrl)?;
            (self.link.url, page) = self.page(u)?;
        }
        let (url, body) = self.form(&page, "")?.ok_or(Error::Protocol)?;
        self.post = body;
        Ok(Some(url))
    }

    pub(super) fn form(&self, p: &str, key: &str) -> Result<Option<(Url, Option<String>)>, Error> {
        let forms = jd_form::DocumentParser::new()
            .map_err(|_| Error::Protocol)?
            .forms(p)
            .map_err(|_| Error::Protocol)?;
        let Some(form) = forms.into_iter().find(|f| {
            key.is_empty() || f.fields.iter().any(|v| v.field.key.as_deref() == Some(key))
        }) else {
            return Ok(None);
        };
        let mut u = self
            .link
            .url
            .join(form.action.as_deref().unwrap_or(""))
            .map_err(|_| Error::InvalidUrl)?;
        if u.origin() != self.link.url.origin() {
            return Err(Error::InvalidUrl);
        }
        let mut pairs = url::form_urlencoded::Serializer::new(String::new());
        for f in form.fields {
            if !f.field.disabled
                && let Some(k) = f.field.key
            {
                if k == "confirm" {
                    pairs
                        .append_pair("confirm.x", "62")
                        .append_pair("confirm.y", "70");
                } else {
                    pairs.append_pair(&k, f.field.value.as_deref().unwrap_or_default());
                }
            }
        }
        let body = pairs.finish();
        if form.method == jd_form::method::Method::Post {
            return Ok(Some((u, Some(body))));
        }
        if !body.is_empty() {
            u.set_query(Some(&body));
        }
        Ok(Some((u, None)))
    }
    pub(super) fn name_ext(&mut self, title: &str, ext: &str) {
        let title = title.trim();
        let suffix = format!(".{ext}");
        self.info.name = if title
            .to_ascii_lowercase()
            .ends_with(&suffix.to_ascii_lowercase())
        {
            title.to_owned()
        } else {
            format!("{title}{suffix}")
        };
    }
}
fn ajax() -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    h
}
