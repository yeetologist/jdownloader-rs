use super::{Error, HeaderMap, Url, Visit, first, header, hostweb, join, length, rx, size, wait};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::time::Duration;

pub(super) fn errors(site: &str, b: &str) -> Result<(), Error> {
    if rx!(r#"g-recaptcha\b|h-captcha\b|cf-turnstile\b"#).is_match(b) {
        return Err(Error::CaptchaRequired);
    }
    if rx!(r"access denied|permission denied").is_match(b) {
        return Err(Error::Restricted);
    }
    if rx!(r"login required|please log in to download").is_match(b) {
        return Err(Error::AccountRequired);
    }
    if site == "filehorst.de"
        && rx!(r"Bitte versuche es nochmal|Dein Download konnte nicht gefunden werden").is_match(b)
    {
        return Err(wait(300));
    }
    let offline = match site {
        "filehorst.de" => rx!(r"Fehler:\s*Die angegebene Datei wurde nicht gefunden"),
        "5mod-file.ru" => rx!(r"Файл не найден"),
        "poopeegirls.com" => rx!(r"404\.html"),
        "xpornium.net" => rx!(r#"class=["']error["']"#),
        "moviefap.com" => rx!(r"video does not exist"),
        "freefuckvidz.com" => rx!(r"Removed from Free Fuck"),
        "gloria.tv" => rx!(r#"class=["']missing["']"#),
        "trainbit.com" => rx!(r"Desired file is removed|Desired folder owner account is disabled"),
        "pornziz.com" | "xnhub.com" => rx!(r"Invalid Video ID"),
        "my-files.su" => rx!(r"Файл был удалён"),
        _ => return Ok(()),
    };
    if offline.is_match(b) {
        Err(Error::NotFound)
    } else {
        Ok(())
    }
}
fn form(base: &Url, b: &str, id: &str) -> Result<(Url, Option<String>), Error> {
    let forms = jd_form::DocumentParser::new()
        .map_err(|_| Error::Protocol)?
        .forms(b)
        .map_err(|_| Error::Protocol)?;
    let selected = forms.iter().find(|f| {
        if id == "index.php" {
            f.action.as_deref().is_some_and(|a| a.ends_with(id))
        } else {
            f.properties.get("id").is_some_and(|v| v == id)
        }
    });
    let f = selected.or_else(|| forms.first()).ok_or(Error::Protocol)?;
    let mut u = join(base, f.action.as_deref().unwrap_or(""))?;
    if u.origin() != base.origin() {
        return Err(Error::InvalidUrl);
    }
    let body = jd_form::postvars::body(&jd_form::form_data(&f.fields, None));
    if f.method == jd_form::method::Method::Post {
        return Ok((u, Some(body)));
    }
    if !body.is_empty() {
        u.set_query(Some(&body));
    }
    Ok((u, None))
}
impl Visit<'_> {
    pub(super) fn extract(&mut self) -> Result<Option<Url>, Error> {
        let site = self.link.site;
        if site == "gloria.tv" {
            return Err(Error::Unsupported);
        }
        if site == "trainbit.com" {
            return self.trainbit();
        }
        let (base, b) = self.page(self.link.url.clone())?;
        let fid = &self.link.fid;
        match site {
            "filehorst.de" => self.horst(&base, &b),
            "5mod-file.ru" => {
                first(
                    rx!(r#"href=['"][^/'"]+/([^/'"]+)['"]\s+class=['"]download"#),
                    &b,
                )
                .ok_or(Error::Protocol)?
                .clone_into(&mut self.info.name);
                self.info.size = first(rx!(r"Скачать[^<>]*?([0-9.]+ [a-z]{2,5})<"), &b)
                    .and_then(|v| size(v, None));
                if !self.download {
                    return Ok(None);
                }
                let (url, post) = form(&base, &b, "index.php")?;
                self.post = post;
                Ok(Some(url))
            }
            "espafiles.com" => {
                self.fields(
                    first(rx!(r"<span>Nombre\s*:\s*</span>([^<]+)"), &b),
                    first(rx!(r"<span>Size\s*:\s*</span>([^<]+)"), &b),
                );
                join(&base, &format!("/get/{}", self.link.fid)).map(Some)
            }
            "my-files.su" => {
                if !b.contains("FileProperties") {
                    return Err(Error::NotFound);
                }
                self.info.md5 = first(rx!(r"Контрольная сумма файла[^:]*:\s*([a-f0-9]{32})"), &b)
                    .map(str::to_owned);
                let count = first(rx!(r"Размер файла\s*:\s*([^<]+)"), &b).map(|s| {
                    s.replace("Мбайт", "MB")
                        .replace("Кбайт", "KB")
                        .replace("Гбайт", "GB")
                });
                self.fields(
                    first(rx!(r#"<h2[^>]+itemprop=["']name["'][^>]*>([^<]+)"#), &b),
                    count.as_deref(),
                );
                first(rx!(r#"["'](https?://[^/"']+/Save/[^<>"']+)["']"#), &b)
                    .or_else(|| first(rx!(r#"itemprop=["']url["']\s+href=["']([^"']+)"#), &b))
                    .map(|p| join(&base, p))
                    .transpose()
            }
            "webmshare.com" => {
                let (base, b) = if rx!(r#"<form[^>]+id=["']is_adult["']"#).is_match(&b) {
                    let (u, post) = form(&base, &b, "is_adult")?;
                    self.submit(u, post)?
                } else {
                    (base, b)
                };
                let fid = &self.link.fid;
                if !b.contains(&format!("/play/{fid}"))
                    && first(rx!(r#"report_id\s*:\s*['"]([a-z0-9]+)"#), &b) != Some(fid)
                {
                    return Err(Error::NotFound);
                }
                let title = super::media::title(&b)
                    .and_then(|s| s.strip_suffix(" — webmshare"))
                    .unwrap_or(fid);
                self.info.name = format!("{}.webm", title.trim());
                join(&base, &format!("https://webmshare.com/download-webm/{fid}")).map(Some)
            }
            "xpornium.net" => {
                self.info.name = format!("{fid}.mp4");
                if !self.download {
                    return Ok(None);
                }
                let (u, embed) = self.page(join(&base, &format!("/embed/{fid}"))?)?;
                let encoded =
                    first(rx!(r#"XPSYS\(['"]([^'"]+)['"]\)"#), &embed).ok_or(Error::Protocol)?;
                let bytes = STANDARD.decode(encoded).map_err(|_| Error::Protocol)?;
                join(
                    &u,
                    std::str::from_utf8(&bytes).map_err(|_| Error::Protocol)?,
                )
                .map(Some)
            }
            _ => self.video(&base, &b),
        }
    }
    fn fields(&mut self, name: Option<&str>, count: Option<&str>) {
        if let Some(n) = name {
            n.clone_into(&mut self.info.name);
        }
        self.info.size = count.and_then(|s| size(s, None));
    }
    fn horst(&mut self, base: &Url, b: &str) -> Result<Option<Url>, Error> {
        self.fields(
            first(rx!(r"Dateiname:\s*</td>\s*<td>([^<]+)"), b),
            first(rx!(r"Dateigröße:\s*</td>\s*<td>([^<]+)"), b),
        );
        self.info.md5 = first(rx!(r"MD5:\s*</td>\s*<td>\s*([a-f0-9]{32})"), b).map(str::to_owned);
        if !self.download {
            return Ok(None);
        }
        let cap = rx!(r#"downloadWait\(([0-9]+),\s*["']([^"']+)"#)
            .captures(b)
            .ok_or(Error::Protocol)?;
        let seconds = cap
            .get(1)
            .and_then(|m| m.as_str().parse::<u64>().ok())
            .ok_or(Error::Protocol)?;
        if seconds > 300 {
            return Err(wait(seconds));
        }
        for _ in 0..seconds {
            for ms in [250, 250, 250, 251] {
                if self.cancel.is_cancelled() {
                    return Err(Error::Cancelled);
                }
                self.api.pause(Duration::from_millis(ms));
            }
        }
        let mut queue = join(base, "/downloadQueue.php")?;
        queue
            .query_pairs_mut()
            .append_pair("file", &self.link.fid)
            .append_pair("fhuid", cap.get(2).ok_or(Error::Protocol)?.as_str());
        let (u, html) = self.page(queue)?;
        join(
            &u,
            first(rx!(r#"["'](downloadNow[^<>"']+)"#), &html).ok_or(Error::Protocol)?,
        )
        .map(Some)
    }
    fn trainbit(&mut self) -> Result<Option<Url>, Error> {
        let mut u = self.link.url.clone();
        self.info.name = u
            .path()
            .rsplit('/')
            .next()
            .and_then(hostweb::text::url_name)
            .ok_or(Error::Protocol)?;
        for _ in 0..=5 {
            let r = self.request(&u, None, HeaderMap::new())?;
            if let Some(next) = hostweb::redirect(r.status(), r.headers(), &u) {
                u = join(&u, next?.as_str())?;
                continue;
            }
            let name = jd_form::disposition::filename(
                r.headers()
                    .get(header::CONTENT_DISPOSITION)
                    .and_then(|v| v.to_str().ok()),
            );
            let mime = r
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if name.is_some()
                || (!mime.is_empty() && !mime.starts_with("text/") && !mime.contains("json"))
            {
                if let Some(n) = name {
                    self.info.name = n;
                }
                self.info.size = length(&r);
                return Ok(Some(u));
            }
            let b = hostweb::read_text(r)?;
            errors(self.link.site, &b)?;
            if !u.as_str().contains(&self.link.fid) {
                return Err(Error::NotFound);
            }
            self.info.size=first(rx!(r#"(?:class=["']badge badge-success\s*mb-3["']|for=["']filesize["'])[^>]*>([^<]+)"#),&b).and_then(|v|size(v,None));
            if !self.download {
                return Ok(None);
            }
            self.referer = u.clone();
            let (target, post) = form(&u, &b, "form1")?;
            let (base, page) = self.submit(target, post)?;
            let path = first(
                rx!(r#"["'](https?[^"']+)["']\s+id=["']downloadlink"#),
                &page,
            )
            .or_else(|| first(rx!(r#"href=["']([^"']+)["']>Download</a>"#), &page))
            .or_else(|| first(rx!(r#"["'](https?://[^/"']+/files/[0-9]+/[^"']+)"#), &page))
            .ok_or(Error::Protocol)?;
            return join(&base, path).map(Some);
        }
        Err(Error::Protocol)
    }
}
