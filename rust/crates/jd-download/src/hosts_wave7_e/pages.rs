use super::{Error, HeaderMap, HeaderValue, Url, Visit, first, hostweb, join, rx, size, wait};
pub(super) fn errors(site: &str, b: &str) -> Result<(), Error> {
    let gone = match site {
        "1x.com" => rx!(r">\s*(?:We cannot find that|404\s*</div)"),
        "orgasm.com" => rx!(r"Movie Not Found"),
        "sendfile.su" => rx!(r"Файл не найден\."),
        "4players.de" => rx!(r"download_start/Downloads/Download/\.html"),
        "filebig.net" => rx!(r">File (?:not found<|has been deleted)"),
        "uafile.com" => rx!(r">\s*Неверный линк"),
        "inbox.lv" => rx!(r">\s*File has been deleted or is no longer shared"),
        "easypaste.org" => rx!(r">\s*(?:file was removed|File does not exist)\s*<"),
        _ => rx!(r"<title>\s*404\b"),
    };
    if gone.is_match(b) {
        return Err(Error::NotFound);
    }
    if site == "inbox.lv" && rx!(r"Parallel download limit reached").is_match(b)
        || site == "hornoxe.com" && b.contains("No htmlCode read")
    {
        return Err(wait(3600));
    }
    if site == "3adisk.com" && b.contains("文件不存在！") {
        return Err(Error::RateLimited(None));
    }
    if rx!(r"captcha required|g-recaptcha\b|h-captcha\b|cf-turnstile\b").is_match(b) {
        return Err(Error::CaptchaRequired);
    }
    let account = rx!(
        r"(?:premium|members?)[ -]only|(?:login|account|premium membership|sign in) required|please (?:log in|sign in)"
    );
    if account.is_match(b) {
        return Err(Error::AccountRequired);
    }
    if rx!(r"access denied|geo.blocked|private video").is_match(b) {
        return Err(Error::Restricted);
    }
    if let Some(n) =
        first(rx!(r"(?:please wait|retry in)\s+([0-9]+)\s*sec"), b).and_then(|n| n.parse().ok())
    {
        return Err(wait(n));
    }
    if rx!(r"too many requests|rate limit exceeded").is_match(b) {
        return Err(Error::RateLimited(None));
    }
    Ok(())
}

impl Visit<'_> {
    pub(super) fn extract(&mut self) -> Result<Option<Url>, Error> {
        let site = self.link.site;
        let mut page = self.link.url.clone();
        match site {
            "hightail.com" => return Err(Error::NotFound),
            "hornoxe.com" => return Ok(Some(page)),
            "film.bild.de" if !rx!(r".+[0-9]{5,8}").is_match(&self.link.fid) => {
                return Err(Error::NotFound);
            }
            "uafile.com" => {
                for key in ["mfh_mylang", "yab_mylang"] {
                    self.cookies.set_domain(site, key, "en");
                }
            }
            "easypaste.org" => page.set_query(Some("lang=en")),
            _ => {}
        }
        let (mut base, mut b) = self.page(page)?;
        if site == "easypaste.org"
            && let Some(next) = first(
                rx!(
                    r#"<script>\s*location\.href\s*=\s*["'](https?://(?:www\.)?(?:przeklej|easypaste)\.org/file/[^"']+)["']"#
                ),
                &b,
            )
        {
            (base, b) = self.page(join(&base, next)?)?;
        }
        let fid = &self.link.fid;
        if match site {
            "3adisk.com" => {
                base.path() == "/error.htm" && base.query() == Some("aspxerrorpath=/down.aspx")
            }
            "sendfile.su" => base.path() == "/msg.php" && base.query() == Some("error"),
            "turkcealtyazi.org" => base.as_str().len() < 38,
            "inbox.lv" => !base.as_str().contains(fid),
            _ => false,
        } {
            return Err(Error::NotFound);
        }
        self.link.url = base.clone();
        match site {
            "1x.com" | "orgasm.com" | "film.bild.de" | "reverbnation.com" | "mathworks.com"
            | "stern.de" => return self.media(&base, &b),
            "3adisk.com" => {
                self.fields(
                    first(rx!(r#"class="downtb"\s+title="([^"]+)""#), &b),
                    first(rx!(r#"class="downtb".*?>([^<>]*?B(?:yte)?s?)<"#), &b),
                    true,
                )?;
                if self.download {
                    return target(
                        &base,
                        first(
                            rx!(r#""(https?://(?:www\.)?3adisk\.com/mypane\.aspx\?[^"]+)""#),
                            &b,
                        ),
                    );
                }
            }
            "sendfile.su" => return self.sendfile(&b),
            "turkcealtyazi.org" => return self.subtitle(&base, &b),
            "filebig.net" => return self.filebig(&b),
            "easypaste.org" => return self.paste(&base, &b),
            _ => return self.simple(&base, &b),
        }
        Ok(None)
    }
    fn fields(
        &mut self,
        name: Option<&str>,
        bytes: Option<&str>,
        required: bool,
    ) -> Result<(), Error> {
        if let Some(n) = name {
            n.trim().clone_into(&mut self.info.name);
        }
        self.info.size = bytes.and_then(|s| size(s, None));
        if required && (name.is_none() || self.info.size.is_none()) {
            return Err(Error::Protocol);
        }
        Ok(())
    }
    fn simple(&mut self, base: &Url, b: &str) -> Result<Option<Url>, Error> {
        let path = match self.link.site {
            "4players.de" => {
                self.fields(
                    first(rx!(r#"class="infoval filename">([^<]+)"#), b),
                    first(
                        rx!(r#"Dateigröße\s*:\s*</label>\s*<div[^>]*class="infoval"[^>]*>([^<]+)"#),
                        b,
                    ),
                    false,
                )?;
                return join(
                    base,
                    &format!(
                        "/services/downloadmanager/download.php?action=start_now&DOWNLOADID={}",
                        self.link.fid
                    ),
                )
                .map(Some);
            }
            "uafile.com" => {
                self.fields(
                    first(rx!(r">\s*Имя файла:\s*</b>\s*<[^>]*>([^<]+)"), b),
                    first(rx!(r"<b>\s*Размер:\s*</b>([^<]+)"), b),
                    false,
                )?;
                first(rx!(r#"(/download2\.php[^<>"'\\\s]+)"#), b)
            }
            "inbox.lv" => {
                let bytes =
                    first(rx!(r">\s*(\d+(?:\.\d{1,2})? [GKMT])\s*<"), b).map(|n| format!("{n}b"));
                self.fields(
                    first(rx!(r"<title>([^<]+) - Inbox\.lv Files</title>"), b),
                    bytes.as_deref(),
                    false,
                )?;
                first(rx!(r#""([^"]*/download/[^"]+)""#), b)
            }
            _ => return Err(Error::InvalidUrl),
        };
        if self.download {
            target(base, path)
        } else {
            Ok(None)
        }
    }
    fn sendfile(&mut self, b: &str) -> Result<Option<Url>, Error> {
        self.fields(
            first(rx!(r"<td>Название</td>\s*<td>([^<]+)</td>"), b),
            first(rx!(r"\((\d+B)\)"), b),
            true,
        )?;
        self.info.md5 = first(rx!(r"<td>MD5</td>\s*<td>([a-f0-9]{32})</td>"), b).map(str::to_owned);
        if !self.download {
            return Ok(None);
        }
        let server = first(rx!(r"var server_id\s*=\s*(\d+);"), b).ok_or(Error::Protocol)?;
        let mut h = HeaderMap::new();
        h.insert(
            "x-requested-with",
            HeaderValue::from_static("XMLHttpRequest"),
        );
        let url = join(&self.link.url, "https://sendfile.su/get_download_link.php")?;
        let response = self.request(&url, Some(format!("file_id={}", self.link.fid)), h)?;
        let body = hostweb::read_text(response)?;
        errors(self.link.site, &body)?;
        let token = body.trim();
        if token.len() > 500 || token.is_empty() || token.contains(['<', '>']) {
            return Err(Error::Protocol);
        }
        join(
            &url,
            &format!(
                "https://s{server}.sendfile.su/download/{}/{token}",
                self.link.fid
            ),
        )
        .map(Some)
    }
    fn subtitle(&mut self, base: &Url, b: &str) -> Result<Option<Url>, Error> {
        let name = first(
            rx!(r#"class="portalust"\s+id="altyazilar">\s*<h5>([^<]+)"#),
            b,
        )
        .or_else(|| first(rx!(r#"class="portalust">\s*<h1>([^<]+)<span"#), b))
        .unwrap_or(&self.link.fid);
        self.info.name = format!("{}.rar", name.trim());
        self.info.size = first(
            rx!(r#">Boyut:</div>\s*<div class="sub-right-container">([^<]+)"#),
            b,
        )
        .and_then(|s| size(s, None));
        if !self.download {
            return Ok(None);
        }
        let form = jd_form::DocumentParser::new()
            .map_err(|_| Error::Protocol)?
            .forms(b)
            .map_err(|_| Error::Protocol)?
            .into_iter()
            .find(|f| f.action.as_deref() == Some("/down.php"))
            .ok_or(Error::RateLimited(None))?;
        let mut u = join(base, "/down.php")?;
        let body = jd_form::postvars::body(&jd_form::form_data(&form.fields, None));
        if form.method == jd_form::method::Method::Post {
            self.post = Some(body);
        } else if !body.is_empty() {
            u.set_query(Some(&body));
        }
        Ok(Some(u))
    }
    fn filebig(&mut self, b: &str) -> Result<Option<Url>, Error> {
        self.fields(
            first(rx!(r"<p>File: <strong>([^<]+)"), b)
                .or_else(|| first(rx!(r"<title>Download ([^<]+) file</title>"), b)),
            first(rx!(r"Size: <strong>(\d+)</strong> bytes"), b),
            true,
        )?;
        if !self.download {
            return Ok(None);
        }
        let token = first(rx!(r#"type="hidden"\s+name="t"\s+value="([^"]+)""#), b)
            .ok_or(Error::Protocol)?;
        join(
            &self.link.url,
            &format!("https://www.filebig.net/files/{}?t={token}", self.link.fid),
        )
        .map(Some)
    }
    fn paste(&mut self, base: &Url, b: &str) -> Result<Option<Url>, Error> {
        self.fields(
            first(rx!(r#""name":\s*"([^"]+)""#), b).or_else(|| {
                first(
                    rx!(
                        r"<title>\s*([^<]+?)\s*-\s*file on\s*(?:przeklej|easypaste)\.org\s*</title>"
                    ),
                    b,
                )
            }),
            first(rx!(r#""contentSize":\s*"(\d+)""#), b),
            false,
        )?;
        if !self.download {
            return Ok(None);
        }
        self.premium = b
            .contains("If you want to download this file on high speed, please send SMS on number");
        let path = first(rx!(r#""(/file/download/\w+[^"]*)""#), b).ok_or(if self.premium {
            Error::AccountRequired
        } else {
            Error::NotFound
        })?;
        join(base, &format!("{path}&code=free")).map(Some)
    }
}
fn target(base: &Url, path: Option<&str>) -> Result<Option<Url>, Error> {
    join(base, path.ok_or(Error::Protocol)?).map(Some)
}
