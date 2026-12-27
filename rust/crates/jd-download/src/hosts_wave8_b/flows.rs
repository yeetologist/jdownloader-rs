use super::{
    Error, HeaderMap, Url, Visit, first, header_value, pages, parse_json, rx, size, string,
};
use scraper::{Html, Selector};

impl Visit<'_> {
    pub(super) fn data(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let fid = &self.link.fid;
        match self.link.site {
            "freetp.org" => {
                if let Some(name) = first(rx!(r"Имя:</b></font>([^<]+)<br"), s) {
                    name.trim().clone_into(&mut self.info.name);
                }
                self.info.size =
                    first(rx!(r"Размер:</b></font>([^<]+)<"), s).and_then(|v| size(v, None));
                self.target(&format!(
                    "http://{}/engine/download.php?id={fid}&area=",
                    self.link.url.host_str().ok_or(Error::InvalidUrl)?
                ))
            }
            "vdisk.weibo.com" => {
                let v = first(rx!(r"fileDown\.init\((.*?)\);"), s)
                    .and_then(|raw| parse_json(raw).ok())
                    .unwrap_or_default();
                self.info.name =
                    first(rx!(r#"id=["']page_down_filename["']\s+value="([^"]+)""#), s)
                        .or_else(|| v["name"].as_str())
                        .unwrap_or(fid)
                        .trim()
                        .to_owned();
                self.info.size = first(rx!(r#"class=["']btn_vdisk_size["']>([^<]+)"#), s)
                    .and_then(|v| size(&format!("{}b", v.trim()), None))
                    .or_else(|| v["size"].as_u64())
                    .or_else(|| size(v["size"].as_str()?, None));
                match v["download_list"].get(0).and_then(|v| v.as_str()) {
                    Some(u) => self.target(u),
                    None => Ok(None),
                }
            }
            "transfiles.ru" => {
                if rx!(r#"id=["']browse_btn["']"#).is_match(s) {
                    return Err(Error::NotFound);
                }
                self.info.name = format!("{fid}.zip");
                self.info.size =
                    first(rx!(r"The total size:\s*<span>([^<]+)"), s).and_then(|v| size(v, None));
                if !self.download {
                    return Ok(None);
                }
                let server = first(rx!(r#"var DIP\s*=\s*['"](https?://[^"']+)"#), s)
                    .ok_or(Error::Protocol)?;
                let id =
                    first(rx!(r#"var UP_URL\s*=\s*['"]([0-9]+)['"]"#), s).ok_or(Error::Protocol)?;
                self.target(&format!("{server}/getFiles/{id}"))
            }
            "unkn0wn.cloud" => self.form(s),
            "cloudup.com" => self.cloud(s),
            "xueqiupan.com" => self.disk(s),
            _ => Err(Error::InvalidUrl),
        }
    }
    fn form(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let meta = rx!(
            r#"property=["']twitter:title["']\s*content="([^"]*) \((\d+\.\d{1,2} [A-Za-z]+)\)""#
        )
        .captures(s);
        if let Some(name) = first(rx!(r#"style=["']text-align: center;["']>([^<]+)"#), s)
            .or_else(|| Some(meta.as_ref()?.get(1)?.as_str()))
        {
            name.trim().clone_into(&mut self.info.name);
        }
        self.info.size = meta.and_then(|c| size(c.get(2)?.as_str(), None));
        if !self.download {
            return Ok(None);
        }
        let doc = Html::parse_document(s);
        let forms = Selector::parse("form[action]").map_err(|_| Error::Protocol)?;
        let inputs = Selector::parse("input[name]:not([disabled])").map_err(|_| Error::Protocol)?;
        let form = doc
            .select(&forms)
            .find(|f| f.attr("action").is_some_and(|v| v.ends_with("file")))
            .ok_or(Error::Protocol)?;
        let mut u = self
            .link
            .url
            .join(form.attr("action").ok_or(Error::Protocol)?)
            .map_err(|_| Error::InvalidUrl)?;
        if u.origin() != self.link.url.origin() {
            return Err(Error::InvalidUrl);
        }
        let mut fields = url::form_urlencoded::Serializer::new(String::new());
        for input in form.select(&inputs) {
            match input.attr("type").unwrap_or_default() {
                "button" | "reset" | "file" => continue,
                "radio" | "checkbox" if input.attr("checked").is_none() => continue,
                _ => {}
            }
            fields.append_pair(
                input.attr("name").ok_or(Error::Protocol)?,
                input.attr("value").unwrap_or_default(),
            );
        }
        let body = fields.finish();
        if form
            .attr("method")
            .is_some_and(|v| v.eq_ignore_ascii_case("post"))
        {
            self.post = Some(body);
        } else if !body.is_empty() {
            u.set_query(Some(&body));
        }
        Ok(Some(u))
    }
    fn cloud(&mut self, s: &str) -> Result<Option<Url>, Error> {
        if !s.contains("JSON.parse(decodeURIComponent('") {
            return Err(Error::Protocol);
        }
        let mut h = HeaderMap::new();
        for (key, re) in [
            (
                "x-mydb-socketid",
                rx!(r#"mydb_socket_id\s*=\s*["']([^"']+)"#),
            ),
            ("x-csrf-token", rx!(r#"csrfToken\s*=\s*["']([^"']+)"#)),
        ] {
            if let Some(v) = first(re, s) {
                h.insert(key, header_value(v)?);
            }
        }
        let path = format!("/files/{}", self.link.fid);
        let (_, r) = self.request(self.join(&format!("{path}?mydb=1"))?, None, h)?;
        let v = parse_json(&pages::text(r)?)?;
        if v["type"] != "file"
            || v["removed"] == true
            || v["removed"] == "true"
            || v["removed"] == 1
        {
            return Err(Error::NotFound);
        }
        string(&v["filename"])?.clone_into(&mut self.info.name);
        self.info.size = v["size"]
            .as_u64()
            .or_else(|| v["size"].as_str()?.parse().ok());
        self.target(&format!("https://cloudup.com{path}/download"))
    }
    fn disk(&mut self, s: &str) -> Result<Option<Url>, Error> {
        if let Some(name) = first(rx!(r#"class=["']span8["']>\s*<h1>([^<]+)"#), s) {
            name.trim().clone_into(&mut self.info.name);
        }
        self.info.size =
            first(rx!(r"文件大小：([^<]+)"), s).and_then(|v| size(&format!("{}b", v.trim()), None));
        if !self.download {
            return Ok(None);
        }
        let body = format!("action=load_down_addr1&file_id={}", self.link.fid);
        let (_, r) = self.request(self.join("/ajax.php")?, Some(body), self.xhr()?)?;
        let ajax = pages::text(r)?;
        let src = first(rx!(r#""([^"]*dl\.php[^"]+)""#), &ajax)
            .or_else(|| first(rx!(r#"true\|<a href="([^"]+)"#), &ajax))
            .or_else(|| first(rx!(r#"true\|(http[^<>"]+)"#), &ajax))
            .ok_or(Error::AccountRequired)?;
        self.target(src.trim())
    }
}
