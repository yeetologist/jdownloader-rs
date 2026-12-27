use super::{
    Error, Url, Value, Visit, decode, first, is_file, number, parse_json, rx, size, string,
    validate, wait,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::time::{SystemTime, UNIX_EPOCH};

impl Visit<'_> {
    pub(super) fn pdf(&mut self, p: &str) -> Result<Option<Url>, Error> {
        if p.chars().count() < 100 {
            return Err(Error::NotFound);
        }
        let slug =
            first(rx!(r"/([^/]+)-e[0-9]+\.html$"), &self.info.canonical).ok_or(Error::Protocol)?;
        self.info.name = format!("{}.pdf", slug.replace('-', " ").trim());
        self.info.size =
            rx!(r#"class=["']info-green["']>\s*([0-9]+(?:\.[0-9]{1,2})?\s*[a-z]{1,2})\s*<"#)
                .captures_iter(p)
                .find_map(|c| size(c.get(1)?.as_str(), Some(true)));
        if !self.download {
            return Ok(None);
        }
        let session = first(rx!(r"session=([a-f0-9]+)"), p).ok_or(Error::Protocol)?;
        let mut b = [0u8];
        getrandom::fill(&mut b).map_err(|_| Error::Io)?;
        let html = self.read(&format!(
            "/ebook/broken?id={}&session={session}&r={}",
            self.link.fid,
            b[0] % 100
        ))?;
        let src = first(rx!(r#"["'](/download\.pdf[^"']+ext=pdf[^"']*)["']"#), &html)
            .or_else(|| {
                first(
                    rx!(r#"href=["'](https?://[^"']+)["'][^>]*>\s*Go to PDF"#),
                    &html,
                )
            })
            .ok_or(Error::Protocol)?;
        if src.contains("welib.org") {
            return Err(Error::Unsupported);
        }
        self.target(src)
    }
    pub(super) fn mods(&mut self, p: &str) -> Result<Option<Url>, Error> {
        if let Some(name) = first(rx!(r#"<h1 class=["']title-5["'][^>]*>([^<]+)"#), p)
            .or_else(|| first(rx!(r"<title>([^<]+)"), p))
        {
            name.trim().clone_into(&mut self.info.name);
        }
        self.info.size = first(rx!(r#"<span class=["']text-1["'][^>]*>([^<]+)"#), p)
            .and_then(|s| size(s, Some(true)));
        if let Some(src) = first(
            rx!(r#"<a\s+id=["']download-link["'][^>]*href=["']([^"']+)"#),
            p,
        ) {
            return self.target(src);
        }
        self.blocked(Error::CaptchaRequired)
    }
    pub(super) fn archive(&mut self, p: &str) -> Result<Option<Url>, Error> {
        if p.contains("The file you are looking for was not found") {
            return Err(Error::NotFound);
        }
        self.info.name = format!("{}.zip", self.link.fid);
        if !self.download {
            return Ok(None);
        }
        if p.chars().count() <= 100 {
            return Err(wait(60));
        }
        if rx!(r"g-recaptcha|recaptcha/api").is_match(p) {
            return Err(Error::CaptchaRequired);
        }
        self.form(p)
    }
    pub(super) fn mega(&mut self, p: &str) -> Result<Option<Url>, Error> {
        if rx!(
            r"title-download-bold wow fadeIn|Wrzuta, której szukasz, wygasła lub została usunięta"
        )
        .is_match(p)
        {
            return Err(Error::NotFound);
        }
        let count = first(rx!(r"<span>([0-9]+)</span>\s*pliki"), p)
            .and_then(|n| n.parse::<u64>().ok())
            .unwrap_or(1);
        let title = first(rx!(r#"<h1 class="h3">Pobierz - ([^<]+)"#), p)
            .unwrap_or(&self.link.fid)
            .trim();
        self.info.name = match count {
            0 => return Err(Error::NotFound),
            1 => first(rx!(r#"<span class="ml-2"[^>]*>([^<]+)"#), p)
                .unwrap_or(title)
                .to_owned(),
            _ if title.to_ascii_lowercase().ends_with(".zip") => title.to_owned(),
            _ => format!("{title}.zip"),
        };
        self.info.size = first(rx!(r#"<span class="text-muted"[^>]*>([0-9][^<]+)"#), p)
            .and_then(|s| size(s, Some(true)));
        self.form(p)
    }
    fn form(&mut self, p: &str) -> Result<Option<Url>, Error> {
        if !self.download {
            return Ok(None);
        }
        let form = jd_form::DocumentParser::new()
            .map_err(|_| Error::Protocol)?
            .forms(p)
            .map_err(|_| Error::Protocol)?
            .into_iter()
            .next()
            .ok_or(Error::Protocol)?;
        let mut u = self
            .link
            .url
            .join(form.action.as_deref().unwrap_or(""))
            .map_err(|_| Error::InvalidUrl)?;
        validate(self.link.site, &u)?;
        let mut pairs = url::form_urlencoded::Serializer::new(String::new());
        for f in form.fields {
            if !f.field.disabled
                && let Some(key) = f.field.key
            {
                pairs.append_pair(&key, f.field.value.as_deref().unwrap_or_default());
            }
        }
        let body = pairs.finish();
        if form.method == jd_form::method::Method::Post {
            if u.origin() != self.link.url.origin() {
                return Err(Error::InvalidUrl);
            }
            self.post = Some(body);
        } else if !body.is_empty() {
            u.set_query(Some(&body));
        }
        Ok(Some(u))
    }
    pub(super) fn share(&mut self, p: &str) -> Result<Option<Url>, Error> {
        if rx!(r#"class="owner"><|(?:isdeleted|isrevoked)\s*:\s*true"#).is_match(p) {
            return Err(Error::NotFound);
        }
        if rx!(r"pwd-verify-view|canNotAccess\s*:\s*true").is_match(p) {
            return Err(Error::Restricted);
        }
        if rx!(r"isdir\s*:\s*true").is_match(p) {
            return Err(Error::Unsupported);
        }
        let data = first(rx!(r"var PageInfo\s*=\s*(\{.*?\});"), p).unwrap_or(p);
        let name = first(rx!(r#"\bname\s*:\s*['"]([^'"]+)"#), data).ok_or(Error::NotFound)?;
        self.info.name = decode(name.trim());
        self.info.size =
            first(rx!(r#"\bsize\s*:\s*['"]?([0-9]+)"#), data).and_then(|s| s.parse().ok());
        if !self.download {
            return Ok(None);
        }
        if let Some(src) = first(rx!(r#"photoURL:\s*['"]([^'"]+)"#), data) {
            return self.target(src);
        }
        if rx!(r"download_need_signin\s*:\s*true").is_match(data) {
            return Err(Error::AccountRequired);
        }
        let mut u = Url::parse("https://www.jianguoyun.com/d/ajax/fileops/pubFileLink")
            .map_err(|_| Error::InvalidUrl)?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| Error::Io)?
            .as_millis();
        u.query_pairs_mut()
            .append_pair("k", &self.link.fid)
            .append_pair("name", &self.info.name)
            .append_pair("forwin", "1")
            .append_pair("_", &now.to_string());
        let json = parse_json(&self.page(u)?.1)?;
        self.target(string(&json["url"])?)
    }
    pub(super) fn song(&mut self, p: &str) -> Result<Option<Url>, Error> {
        if !is_file(self.link.url.as_str()) || p.contains("/images/404/error.jpg") {
            return Err(Error::NotFound);
        }
        let ext = first(rx!(r#"格式：(?:</em>)?([^<"&]+)"#), p)
            .unwrap_or("mp3")
            .trim();
        let kind = first(rx!(r#"var SongType[^=]*=\s*["']([^"']+)"#), p)
            .unwrap_or_else(|| self.link.url.path().split('/').nth(1).unwrap_or_default());
        let id = first(rx!(r"var SongID[^=]*=\s*([0-9]+)"), p).unwrap_or(&self.link.fid);
        let title = first(rx!(r#"song_title" title="([^"]+)"#), p).unwrap_or(id);
        self.info.name = format!("{kind}-{}-{id}.{ext}", title.trim());
        self.info.size = first(rx!(r#"大小：(?:</em>)?([^<"]+)"#), p)
            .and_then(|s| size(&format!("{s}b"), Some(true)));
        if !self.download {
            return Ok(None);
        }
        let ticket = first(rx!(r#""ticket":\s*"([^"]+)"#), p).ok_or(Error::Protocol)?;
        let bytes = STANDARD.decode(ticket).map_err(|_| Error::Protocol)?;
        let data: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Protocol)?;
        if let Ok(src) = string(&data["file"]) {
            return self.target(src);
        }
        self.song_api(p, &data)
    }
    fn song_api(&mut self, p: &str, ticket: &Value) -> Result<Option<Url>, Error> {
        use md5::{Digest, Md5};
        let key = first(rx!(r#"appkey:\s*['"]([^'"]+)"#), p).ok_or(Error::Unsupported)?;
        let cookies = self
            .cookies
            .header_for(&self.link.url)
            .ok_or(Error::Unsupported)?;
        let values = cookies.to_str().map_err(|_| Error::Protocol)?;
        let cookie = |key: &str| {
            values
                .split(';')
                .find_map(|s| s.trim().strip_prefix(key))
                .filter(|s| !s.is_empty())
                .ok_or(Error::Unsupported)
        };
        let mid = cookie("kg_mid=")?;
        let dfid = cookie("kg_dfid=")?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| Error::Io)?
            .as_secs()
            .to_string();
        let id = number(&ticket["songID"])
            .ok_or(Error::Protocol)?
            .to_string();
        let kind = string(&ticket["songType"])?;
        let mut u = Url::parse("https://5sservice.kugou.com/song/getsongurl")
            .map_err(|_| Error::InvalidUrl)?;
        u.query_pairs_mut().extend_pairs([
            ("appid", "2918"),
            ("clientver", "1000"),
            ("mid", mid),
            ("uuid", mid),
            ("dfid", dfid),
            ("songid", &id),
            ("songtype", kind),
            ("version", "6.6.72"),
            ("clienttime", &now),
        ]);
        let mut parts: Vec<_> = u.query().ok_or(Error::Protocol)?.split('&').collect();
        parts.sort_unstable();
        let digest = Md5::digest(format!("{key}{}{key}", parts.concat()));
        let signature = format!("{:032x}", u128::from_be_bytes(digest.into()));
        u.query_pairs_mut().append_pair("signature", &signature);
        let response = parse_json(&self.page(u)?.1)?;
        if response["success"] == false {
            return Err(Error::Restricted);
        }
        let data = &response["data"];
        for q in ["hq", "sq", "lq"] {
            if let Ok(src) = string(&data[format!("{q}url")]) {
                self.info.size = number(&data[format!("{q}size")]).or(self.info.size);
                if let Some(ext) = data[format!("{q}ext")].as_str()
                    && let Some((stem, _)) = self.info.name.rsplit_once('.')
                {
                    self.info.name = format!("{stem}.{}", ext.trim_start_matches('.'));
                }
                return self.target(src);
            }
        }
        Err(Error::Protocol)
    }
}
