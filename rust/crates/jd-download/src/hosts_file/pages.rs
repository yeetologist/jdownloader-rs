use super::{
    Api, Error, File, HeaderMap, HeaderValue, Link, Method, Page, Session, Url, decode, first,
    join, rx, size, url_name, web::checked,
};

fn title(body: &str, og: bool) -> Option<&str> {
    rx!(r"<meta\b[^>]+>")
        .find_iter(body)
        .map(|m| m.as_str())
        .find_map(|tag| {
            let key = first(rx!(r#"(?:name|property)\s*=\s*["']([^"']+)"#), tag)?;
            if !key.eq_ignore_ascii_case(if og { "og:title" } else { "title" }) {
                return None;
            }
            first(rx!(r#"content\s*=\s*"([^"]+)""#), tag)
                .or_else(|| first(rx!(r"content\s*=\s*'([^']+)'"), tag))
        })
}

impl File {
    pub(super) fn page(
        &mut self,
        s: &mut Session<'_, impl Api>,
        link: &Link,
        download: bool,
        answer: Option<&str>,
    ) -> Result<(), Error> {
        let mut headers = HeaderMap::new();
        if self.host == "fuckingfast.co" {
            for (name, value) in [
                ("sec-fetch-mode", "navigate"),
                ("sec-fetch-user", "?1"),
                ("upgrade-insecure-requests", "1"),
            ] {
                headers.insert(name, HeaderValue::from_static(value));
            }
        }
        let mut p = s.page_with_headers(Method::Get, &link.url, &headers)?;
        if self.host == "fuckingfast.co" && matches!(p.status, 403 | 408 | 416) {
            return Err(Error::Unavailable(3600));
        }
        if self.host == "sourceforge.net" && p.status == 403 {
            return Err(Error::Missing);
        }
        if self.host == "ranoz.gg" && p.status == 500 && title(&p.body, true).is_some() {
            p.status = 200;
        }
        let p = checked(p)?;
        let b = &p.body;
        self.referer = Some(p.url.clone());
        let id = &link.id;
        match self.host {
            "buzzheavier.com" | "fuckingfast.net" => {
                if p.url.path().to_ascii_lowercase().ends_with("/notfound")
                    || rx!(r">\s*File Not Found Or Deleted").is_match(b)
                {
                    return Err(Error::Missing);
                }
                self.metadata(
                    title(b, false),
                    first(rx!(r"Size - ([^<]+) \| Views - \d+"), b).and_then(|n| size(n, None)),
                );
                self.media = join(&p.url, &format!("/{id}/download"))?;
            }
            "fuckingfast.co" => self.fast(s, &p, id, download, answer)?,
            "qiwi.gg" => self.qiwi(&p, id)?,
            "ranoz.gg" => {
                let raw = first(rx!(r">\s*Size\s*</div>\s*<div[^>]*>([^<]+)"), b).or_else(|| {
                    first(
                        rx!(r"page_box_value__xc7Wi.{0,30}?children.{1,8}?(\d+ (?:KB|MB|GB))"),
                        b,
                    )
                });
                self.metadata(title(b, true), raw.and_then(|n| size(n, None)));
                if download {
                    let media = first(rx!(r#""(https?://st\d+\.[^/"\\]+/[^"\\]+)"#), b)
                        .or_else(|| first(rx!(r#""(https?://paster\.vip/[^"\\]+)"#), b));
                    self.media = join(&p.url, &decode(media.ok_or(Error::Invalid)?))?;
                }
            }
            "filebin.net" => {
                if rx!(r">\s*This bin is empty").is_match(b) {
                    return Err(Error::Missing);
                }
                if b.contains("Sorry, Filebin is currently down") {
                    return Err(Error::Unavailable(300));
                }
                self.info.size = first(
                    rx!(r"Total size\s*</dt>\s*<dd[^>]*>[^(]*\((\d+) bytes\)"),
                    b,
                )
                .and_then(|s| s.parse().ok());
                self.media = join(&p.url, &format!("/archive/{id}/zip"))?;
            }
            "transfer.sh" => {
                self.info.size = first(rx!(r"size\s*:\s*<b>([0-9,]+)</b>\s*bytes"), b)
                    .and_then(|s| s.replace(',', "").parse().ok());
                if download {
                    self.media = join(
                        &p.url,
                        &decode(
                            first(rx!(r#"href=["'](https?://[^"']+)["'][^>]*>\s*download"#), b)
                                .ok_or(Error::Invalid)?,
                        ),
                    )?;
                }
            }
            "sourceforge.net" => self.source(s, &p)?,
            _ => return Err(Error::Unsupported),
        }
        Ok(())
    }

    fn qiwi(&mut self, p: &Page, id: &str) -> Result<(), Error> {
        let b = &p.body;
        let name = first(rx!(r#"<h1 class="page_TextHeading[^"]*"[^>]*>([^<]+)"#), b)
            .or_else(|| title(b, true))
            .map(|v| rx!(r" • Download$").replace_all(v.trim(), ""));
        self.metadata(
            name.as_deref(),
            first(
                rx!(r">\s*Download (?:\([^\d]*)?(\d+(?:\.\d+)? [a-z]{2,5})"),
                b,
            )
            .and_then(|n| size(n, None)),
        );
        let ext = self
            .name()
            .and_then(|v| v.rsplit_once('.'))
            .map(|(_, e)| e)
            .filter(|e| rx!(r"^[a-z0-9]+$").is_match(e))
            .map(|e| format!(".{e}"))
            .unwrap_or_default();
        self.media = join(&p.url, &format!("https://spyderrock.com/{id}{ext}"))?;
        Ok(())
    }
    fn fast(
        &mut self,
        s: &mut Session<'_, impl Api>,
        p: &Page,
        id: &str,
        download: bool,
        answer: Option<&str>,
    ) -> Result<(), Error> {
        let b = &p.body;
        self.metadata(
            title(b, false),
            first(rx!(r">\s*Size\s*[:-]\s*([^<]+)\s*\|"), b).and_then(|n| size(n, None)),
        );
        if let Some(raw) = first(rx!(r#"window\.open\(["'](https?://[^"']+)"#), b) {
            self.media = join(&p.url, &decode(raw))?;
            return Ok(());
        }
        let go = format!("/f/{id}/go");
        let needs = b.contains("challenges.cloudflare.com/turnstile/")
            && rx!(r"turnstileSuccess:\s*false").is_match(b);
        if !download {
            if needs {
                self.info.restriction = Some(Error::Captcha);
            }
            return Ok(());
        }
        if !b.contains(&go) {
            return Err(Error::Invalid);
        }
        let body = if needs {
            super::api::turnstile(answer)?
        } else {
            String::new()
        };
        let url = join(&p.url, &go)?;
        let mut h = HeaderMap::new();
        h.insert(
            "referer",
            HeaderValue::from_str(p.url.as_str()).map_err(|_| Error::Invalid)?,
        );
        h.insert(
            "content-type",
            HeaderValue::from_static("application/x-www-form-urlencoded"),
        );
        s.check()?;
        let response = s
            .api
            .post(&url, &h, body, s.cookies().header_for(&url))
            .map_err(|_| Error::Request)?;
        if response.status() == 429 {
            return Err(Error::RateLimited(
                crate::retry::response_delay(&response).unwrap_or(300),
            ));
        }
        if !response.status().is_success() {
            return Err(Error::Unavailable(300));
        }
        self.media = join(
            &url,
            response
                .headers()
                .get("hx-redirect")
                .and_then(|v| v.to_str().ok())
                .ok_or(Error::Invalid)?,
        )?;
        Ok(())
    }

    fn source(&mut self, s: &mut Session<'_, impl Api>, p: &Page) -> Result<(), Error> {
        if rx!(r"Error 404|The page you were looking for cannot be found").is_match(&p.body)
            || rx!(r"could not be found or is not available|This folder has no files")
                .is_match(&p.body)
        {
            return Err(Error::Missing);
        }
        let path = p.url.path().trim_end_matches("/download");
        self.info.name = first(rx!(r#"<div\s+class\s*=\s*"file-name"\s*>([^<]+)"#), &p.body)
            .and_then(url_name)
            .or_else(|| path.rsplit('/').next().and_then(url_name));
        self.info.size = first(
            rx!(r#"(?:(?:file-)?size["']?\s*[:=>]\s*["']?)(\d+(?:\.\d+)?\s*(?:[KMGT]i?B|bytes)?)"#),
            &p.body,
        )
        .and_then(|n| size(n, None));
        if let Some(media) = mirror(p)? {
            self.media = media;
            return Ok(());
        }
        let project = first(rx!(r"^/projects/([^/]+)/"), path).ok_or(Error::Invalid)?;
        if let Some(alt) = first(
            rx!(r#"<b>Download</b>\s*<small title="(/[^<>"]+)""#),
            &p.body,
        ) {
            self.media = join(
                &p.url,
                &format!(
                    "https://master.dl.sourceforge.net/project/{project}{}",
                    decode(alt)
                ),
            )?;
            return Ok(());
        }
        let next = first(
            rx!(r#""(/projects/[^/]+/files/latest/download[^<>"/]*)""#),
            &p.body,
        )
        .filter(|n| n.starts_with(&format!("/projects/{project}/")))
        .ok_or(Error::Missing)?;
        let cont = checked(s.page(Method::Get, &join(&p.url, &decode(next))?)?)?;
        if !cont.url.path().contains("/download")
            || rx!(r"Error encountered|We apologize\. It appears an error has occurred")
                .is_match(&cont.body)
        {
            return Err(Error::Missing);
        }
        self.media = mirror(&cont)?.ok_or(Error::Invalid)?;
        self.referer = Some(cont.url);
        Ok(())
    }
}

fn mirror(p: &Page) -> Result<Option<Url>, Error> {
    let manual = rx!(r#"Please use this\s*<a href="([^"]+)""#);
    let mirror = rx!(r#""(https?://downloads\.sourceforge\.net/project/[^"]+use_mirror=[^"]*)""#);
    let direct =
        rx!(r#"<a href="(https?://downloads\.sourceforge\.net/[^"]+)" class="direct-download""#);
    [manual, mirror, direct]
        .into_iter()
        .find_map(|pattern| first(pattern, &p.body))
        .map(|raw| join(&p.url, &decode(raw)))
        .transpose()
}
