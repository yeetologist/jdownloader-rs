use super::{Error, HeaderMap, Url, Visit, decode, first, is_file, rx, size, wait};
use scraper::{Html, Selector};
use url::form_urlencoded::Serializer;

pub(super) fn errors(site: &str, s: &str) -> Result<(), Error> {
    let captcha = rx!(
        r"captcha_required|/cdn-cgi/challenge-platform/|cf-turnstile-response|ошибка скачивания по рекапче"
    );
    if captcha.is_match(s) {
        return Err(Error::CaptchaRequired);
    }
    if rx!(r"premium only|premium account required|login required|account required").is_match(s) {
        return Err(Error::AccountRequired);
    }
    if rx!(r"access denied by region|geo.blocked|password required").is_match(s) {
        return Err(Error::Restricted);
    }
    match site {
        "gigapeta.com"
            if rx!(r#"big_error["']>\s*404|id=["']page_error"#).is_match(s)
                && !s.contains("To download this file please") =>
        {
            Err(Error::NotFound)
        }
        "gigapeta.com" if s.contains("You will get ability to download next file after") => {
            let mut seconds = 0u64;
            for (pattern, unit) in [
                (rx!(r"(\d+)\s*hr\."), 3600),
                (rx!(r"(\d+)\s*min\."), 60),
                (rx!(r"(\d+)\s*sec\."), 1),
            ] {
                let n = first(pattern, s)
                    .and_then(|n| n.parse::<u64>().ok())
                    .unwrap_or(0);
                seconds = seconds.saturating_add(n.saturating_mul(unit));
            }
            Err(if seconds == 0 {
                Error::RateLimited(None)
            } else {
                wait(seconds)
            })
        }
        "gigapeta.com" if rx!(r"All threads for IP|Due to technical reasons").is_match(s) => {
            Err(Error::RateLimited(None))
        }
        "nonktube.com" if s.contains("error-404 not-found") => Err(Error::NotFound),
        "sdilej.cz" if rx!(r"Soubor byl smazan|výpadek databáze").is_match(s) => {
            Err(Error::NotFound)
        }
        "sdilej.cz" if s.contains("momentálně probíhá jiné stahování") => Err(wait(720)),
        "sdilej.cz" if s.contains("Chyba 6 / Error 6") => Err(wait(3600)),
        "sdilej.cz" if s.contains("Soubor je dočasně nedostupný") => {
            Err(Error::RateLimited(None))
        }
        "issuu.com" if s.contains("We can't find what you're looking for") => Err(Error::NotFound),
        "xunniuyun.com" | "567yun.cn"
            if rx!(r"文件资源若被删除|内容涉及不良信息|文件不存在或已删除").is_match(s) =>
        {
            Err(Error::NotFound)
        }
        _ => Ok(()),
    }
}

pub(super) fn challenge(s: &str) -> bool {
    rx!(r"g-recaptcha|recaptcha/api|captcha\.php|captchastring2|imagecode\.php").is_match(s)
}

impl Visit<'_> {
    pub(super) fn html(&mut self) -> Result<Option<Url>, Error> {
        let site = self.link.site;
        if site == "gigapeta.com" {
            self.cookies.set_domain(site, "lang", "us");
        }
        if site == "pornhex.com"
            && !self.link.url.path().starts_with("/video/embed/")
            && !self.link.fid.contains('-')
        {
            return Err(Error::NotFound);
        }
        let (url, html) = self.page(self.link.url.clone())?;
        if matches!(site, "flash-files.com" | "luscious.net")
            && !url.as_str().contains(&self.link.fid)
            || matches!(site, "nonktube.com" | "sdilej.cz") && !is_file(url.as_str())
        {
            return Err(Error::NotFound);
        }
        self.link.url = url;
        let s = &html;
        match site {
            "flash-files.com" => self.flash(s),
            "gigapeta.com" => self.gigapeta(s),
            "sdilej.cz" => self.sdilej(s),
            "gigabaza.ru" => {
                self.info.name = first(rx!(r"<h2>Страница скачивания ([^<]+)</h2>"), s)
                    .map_or_else(
                        || format!("{}.zip", self.link.fid),
                        |title| format!("{}_{}.zip", self.link.fid, title.trim()),
                    );
                if !self.download {
                    return Ok(None);
                }
                if challenge(s) {
                    return Err(Error::CaptchaRequired);
                }
                let (url, body) = form(&self.link.url, s, false)?;
                self.post = body;
                self.target(url.as_str())
            }
            "kwik.cx" => self.kwik(s),
            "xunniuyun.com" | "567yun.cn" => self.pan(html),
            _ => self.video(s),
        }
    }

    fn metadata(&mut self, name: Option<&str>, bytes: Option<&str>) {
        if let Some(name) = name {
            name.trim().clone_into(&mut self.info.name);
        }
        self.info.size = bytes.and_then(|s| size(s, Some(true)));
    }

    fn flash(&mut self, s: &str) -> Result<Option<Url>, Error> {
        if !rx!(r#"(?:role=["']tabpanel|name=["']hash)"#).is_match(s) {
            return Err(Error::NotFound);
        }
        self.metadata(
            first(
                rx!(r"Filename\s*:\s*(?:&nbsp;?\s*)?(?:<span[^>]*>)?([^<]+)"),
                s,
            ),
            first(rx!(r"Filesize\s*:\s*(?:<span[^>]*>)?([^<]+)"), s),
        );
        if !self.download {
            return Ok(None);
        }
        if challenge(s) {
            return Err(Error::CaptchaRequired);
        }
        let (url, body) = form(&self.link.url, s, true)?;
        let (_, s) = self.request(url, body, HeaderMap::new())?;
        if let Some(n) = first(rx!(r"counter\s*=\s*(\d+)"), &s).and_then(|n| n.parse().ok())
            && n > 600
        {
            return Err(wait(n));
        }
        if challenge(&s) || rx!(r"(?:download(?:file)?|linkgenerate)\.php").is_match(&s) {
            return Err(Error::CaptchaRequired);
        }
        Err(Error::Protocol)
    }

    fn gigapeta(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let register = s.contains("To download this file please");
        if self.download && register {
            return Err(Error::AccountRequired);
        }
        let caps =
            rx!(r#"alt=["']file["']\s*/?>-->(.*?)</td>.*?</tr>.*?<tr>.*?</th>\s*<td>(.*?)</td>"#)
                .captures(s)
                .ok_or(Error::NotFound)?;
        self.metadata(
            caps.get(1).map(|v| v.as_str()),
            caps.get(2).map(|v| v.as_str()),
        );
        if self.download {
            return Err(Error::CaptchaRequired);
        }
        Ok(None)
    }

    fn sdilej(&mut self, s: &str) -> Result<Option<Url>, Error> {
        if let Some(name) = self.link.url.path().split('/').nth(2) {
            self.info.name = name.replace('-', " ");
        }
        self.metadata(
            first(rx!(r"<h1[^>]*>([^<]+)"), s),
            first(rx!(r"Velikost:?\s*</b>([^<]+)"), s),
        );
        if self.info.size == Some(0) {
            return Err(Error::NotFound);
        }
        if !self.link.fid.bytes().all(|b| b.is_ascii_digit())
            && let Some(id) = first(rx!(r#"name=["']file_id["']\s+value=["'](\d+)"#), s)
        {
            self.info.id = format!("sdilej.cz://{id}");
            id.clone_into(&mut self.link.fid);
        }
        if !self.download {
            return Ok(None);
        }
        if let Some(url) = first(
            rx!(r#"<a\s+href=["']([^"']+)["'][^>]*>\s*Stáhnout FREE"#),
            s,
        ) {
            return self.target(url);
        }
        let free = first(
            rx!(r#"allowTransparency="true"></iframe><a href="(/[^"]+)"#),
            s,
        )
        .or_else(|| first(rx!(r#"["'](/download\.php\?id=\d+[^"']*code=[^"']+)"#), s));
        if let Some(url) = free {
            let (_, page) = self.page(self.join(url)?)?;
            if challenge(&page) {
                return Err(Error::CaptchaRequired);
            }
            return Err(Error::Protocol);
        }
        if challenge(s) {
            return Err(Error::CaptchaRequired);
        }
        let id = &self.link.fid;
        if !id.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::Protocol);
        }
        self.target(&format!("/free/index.php?id={id}"))
    }

    fn pan(&mut self, mut s: String) -> Result<Option<Url>, Error> {
        let bytes = first(rx!(r"文件大小\s*：\s*([^<&]+)"), &s).map(|v| format!("{}b", v.trim()));
        self.metadata(first(rx!(r"<h1>([^<]+)</h1>"), &s), bytes.as_deref());
        if !self.download {
            return Ok(None);
        }
        let fid = self.link.fid.clone();
        let xun = self.link.site == "xunniuyun.com";
        if xun
            && let Some(n) = first(rx!(r"var\s+secs\s*=\s*(\d+)"), &s).and_then(|n| n.parse().ok())
            && n > 0
        {
            return Err(wait(n));
        }
        let down2 = s.contains(&format!("down2-{fid}"));
        if down2 {
            s = self.page(self.join(&format!("/down2-{fid}.html"))?)?.1;
        }
        if (xun && s.contains(&format!("/down-{fid}"))) || (!xun && down2) {
            s = self.page(self.join(&format!("/down-{fid}.html"))?)?.1;
        }
        if xun && rx!(r#"true\|(?:<a href=")?vip\.php"#).is_match(&s) {
            return Err(Error::AccountRequired);
        }
        if xun || challenge(&s) {
            return Err(Error::CaptchaRequired);
        }
        let mut body = format!("action=load_down_addr10&file_id={fid}");
        if let Some(sign) = first(rx!(r"sign=([a-f0-9]+)"), &s) {
            body.push_str("&sign=");
            body.push_str(sign);
        }
        let (_, data) = self.request(self.join("/ajax.php")?, Some(body), self.xhr()?)?;
        if rx!(r"(?:account|vip)\.php").is_match(&data) {
            return Err(Error::AccountRequired);
        }
        if let Some(src) = first(rx!(r#"((?:https?://[^/]+)?/dl\.php[^"'\s<]+)"#), &data)
            .or_else(|| first(rx!(r#"true\|(https?://[^<>"\s]+)"#), &data))
        {
            return self.target(src);
        }
        if s.contains("vip.php") {
            return Err(wait(300));
        }
        Err(Error::Protocol)
    }

    fn kwik(&mut self, s: &str) -> Result<Option<Url>, Error> {
        self.info.name = format!("{}.mp4", self.link.fid);
        self.metadata(
            first(rx!(r"File name\s*</strong>\s*:\s*([^<]+)"), s),
            first(
                rx!(r#"Size\s*</strong>\s*:\s*<abbr[^>]*title=["'](\d+)\s*Bytes"#),
                s,
            ),
        );
        if !self.download {
            return Ok(None);
        }
        if challenge(s) {
            return Err(Error::CaptchaRequired);
        }
        let page = decode(
            &s.replace("\\\"", "\"")
                .replace("\\x22", "\"")
                .replace("\\x3d", "="),
        );
        let token =
            first(rx!(r#"name=["']_token["']\s+value=["']([^"']+)"#), &page).ok_or_else(|| {
                if s.contains("var _0x") {
                    Error::Unsupported
                } else {
                    Error::Protocol
                }
            })?;
        self.post = Some(
            Serializer::new(String::new())
                .append_pair("_token", token)
                .finish(),
        );
        self.target(&format!("/d/{}", self.link.fid))
    }
}

fn form(base: &Url, s: &str, flash: bool) -> Result<(Url, Option<String>), Error> {
    let doc = Html::parse_document(s);
    let forms = Selector::parse("form").map_err(|_| Error::Protocol)?;
    let inputs = Selector::parse("input[name]").map_err(|_| Error::Protocol)?;
    let node = doc
        .select(&forms)
        .find(|n| {
            if flash {
                rx!(r"free(?:download)?\.").is_match(n.attr("action").unwrap_or_default())
                    || n.html().contains("Free Download")
            } else {
                n.select(&inputs)
                    .any(|i| i.attr("name") == Some("submit") && i.attr("value") == Some("Скачать"))
            }
        })
        .or_else(|| {
            if flash {
                None
            } else {
                doc.select(&forms).next()
            }
        })
        .ok_or(Error::Protocol)?;
    let mut url = base
        .join(node.attr("action").unwrap_or(""))
        .map_err(|_| Error::InvalidUrl)?;
    if url.origin() != base.origin() {
        return Err(Error::InvalidUrl);
    }
    let mut params = Serializer::new(String::new());
    let mut doc_type = false;
    let mut submit = false;
    for input in node.select(&inputs) {
        let Some(key) = input.attr("name") else {
            continue;
        };
        if input.attr("disabled").is_some()
            || matches!(input.attr("type"), Some("checkbox" | "radio"))
                && input.attr("checked").is_none()
        {
            continue;
        }
        doc_type |= key == "doc_type";
        submit |= key == "submit";
        params.append_pair(key, input.attr("value").unwrap_or_default());
    }
    if !flash && !submit {
        params.append_pair("submit", "Скачать");
    }
    if !flash && !doc_type && s.contains("doc_type") {
        params.append_pair("doc_type", "docx");
    }
    let body = params.finish();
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
