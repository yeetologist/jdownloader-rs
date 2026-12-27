use super::{Error, Gallery, Method, Page, Url, first, join, rx};
use jd_form::{DocumentParser, FormPart, ParsedForm, form_data};

pub(super) fn status(code: u16, host: &str) -> Result<(), Error> {
    match code {
        200..=299 => Ok(()),
        404 | 410 => Err(Error::NotFound),
        403 if matches!(host, "imagevenue.com" | "urlgalleries.com") => Err(Error::NotFound),
        401 => Err(Error::AccountRequired),
        403 if host == "eroprofile.com" => Err(Error::AccountRequired),
        403 | 451 => Err(Error::Restricted),
        429 => Err(Error::RateLimited(None)),
        _ => Err(Error::Network),
    }
}

fn check(p: &Page, host: &str) -> Result<(), Error> {
    status(p.status, host)?;
    let html = &p.body;
    let offline = match host {
        "abload.de" => rx!(r"Ein Bild mit diesem Dateinamen existiert nicht|Dieses Bild wurde gelöscht|Galerie nicht gefunden|Gallery not found").is_match(html),
        "hotpic.cc" => p.url.path() == "/404/" || rx!(r"File Not Found\s*</h1>").is_match(html),
        "eroprofile.com" => rx!(r"Album not found|No (?:photos|albums|videos) found|^No htmlCode read$").is_match(html),
        "imgsrc.ru" => matches!(p.url.path(), "/" | "/main/search.php") || rx!(r"this site does not exist").is_match(html),
        "urlgalleries.com" => p.url.path() == "/not_found_adult.php" || rx!(r"This blog has been closed down|<title> - urlgalleries\.net</title>|ERROR - NO IMAGES AVAILABLE").is_match(html),
        "sxypix.com" => rx!(r#"class=['".](?:gnf|gall_not_found)"#).is_match(html),
        _ => false,
    };
    if offline {
        return Err(Error::NotFound);
    }
    if p.url.path() == "/main/login.php" || rx!(r">\s*(?:You are not allowed to view this profile|You do not have the required privileges to view this page|No access\s*<|Access denied)").is_match(html) {
        return Err(Error::AccountRequired);
    }
    if rx!(r"Die Galerie ist leer|This album is empty").is_match(html) {
        return Err(Error::Empty);
    }
    if !host.starts_with("ffetish.")
        && rx!(r"g-recaptcha|cf-turnstile|data-sitekey|engine/modules/antibot/antibot\.php")
            .is_match(html)
    {
        return Err(Error::CaptchaRequired);
    }
    Ok(())
}

fn gated(s: &str) -> bool {
    rx!(r#"this album requires password|has protected (?:it|his work) from unauthorized access|enter password to continue|name\s*=\s*['"]?passchk|type\s*=\s*['"]?password"#).is_match(s)
}

impl Gallery<'_> {
    pub(super) fn access(&mut self, mut p: Page) -> Result<Page, Error> {
        check(&p, self.host)?;
        if !matches!(self.host, "imgsrc.ru" | "abload.de") {
            return Ok(p);
        }
        let mut submitted = false;
        for _ in 0..6 {
            let html = &p.body;
            if self.host == "imgsrc.ru"
                && let Some(path) = intermediate(&p)
            {
                let url = join(&p.url, path)?;
                p = self.web.page(Method::Get, &url)?;
            } else if self.host=="imgsrc.ru" && rx!(r"This album has not been checked by the moderators yet|Proceed at your own risk").is_match(html) && !p.url.query_pairs().any(|(k,_)|k=="warned"){
                let mut url=p.url.clone();
                url.query_pairs_mut().append_pair("warned","yeah");
                p=self.web.page(Method::Get,&url)?;
            } else if let Some(form) = gate_form(html, self.host)? {
                let protected = gated(html) || self.host == "abload.de";
                if submitted && protected {
                    return Err(Error::PasswordRequired);
                }
                submitted |= protected;
                p = self.submit(&p.url, &form, protected)?;
                if self.host=="imgsrc.ru" && protected{
                    self.imgsrc_token=first(rx!(r"\?pwd=([a-z0-9]{32})"),&p.body).map(str::to_owned);
                }
            } else if self.host=="imgsrc.ru" && gated(html) {
                return Err(Error::PasswordRequired);
            } else {
                return Ok(p);
            }
            check(&p, self.host)?;
        }
        Err(Error::Protocol)
    }

    fn submit(&mut self, base: &Url, form: &ParsedForm, protected: bool) -> Result<Page, Error> {
        let mut url = match form.action.as_deref() {
            None | Some("") => base.clone(),
            Some(raw) => join(base, raw)?,
        };
        if url.origin() != base.origin()
            || !base.host_str().is_some_and(|h| {
                h == self.host
                    || h.strip_prefix("www.") == Some(self.host)
                    || matches!(
                        h,
                        "imgsrc.ro" | "imgsrc.su" | "www.imgsrc.ro" | "www.imgsrc.su"
                    )
            })
        {
            return Err(Error::Restricted);
        }
        let mut data = url::form_urlencoded::Serializer::new(String::new());
        for part in form_data(&form.fields, None) {
            let FormPart::Variable { key, value } = part else {
                return Err(Error::Protocol);
            };
            if protected && key == "pwd" {
                continue;
            }
            data.append_pair(
                &unquote(&key),
                &value.as_deref().map_or_else(String::new, unquote),
            );
        }
        if protected {
            let pwd = self
                .options
                .password
                .as_deref()
                .filter(|s| !s.is_empty())
                .ok_or(Error::PasswordRequired)?;
            data.append_pair("pwd", pwd);
            self.password = Some(pwd.to_owned());
        }
        let method = if form.method == jd_form::method::Method::Get {
            url.set_query(Some(&data.finish()));
            Method::Get
        } else {
            Method::Post(data.finish())
        };
        Ok(self.web.page(method, &url)?)
    }
}

fn unquote(s: &str) -> String {
    percent_encoding::percent_decode_str(&s.replace('+', " "))
        .decode_utf8_lossy()
        .into_owned()
}

fn gate_form(html: &str, host: &str) -> Result<Option<ParsedForm>, Error> {
    if !rx!(r"<form\b").is_match(html) {
        return Ok(None);
    }
    let forms = DocumentParser::new()
        .map_err(|_| Error::Protocol)?
        .forms(html)
        .map_err(|_| Error::Protocol)?;
    Ok(forms.into_iter().find(|form| {
        let pwd = form
            .fields
            .iter()
            .any(|f| f.field.key.as_deref() == Some("pwd"));
        if host == "abload.de" {
            pwd
        } else {
            gated(&form.html)
                || pwd && gated(html)
                || rx!(r#"value\s*=\s*['"]Continue"#).is_match(&form.html)
        }
    }))
}

fn intermediate(p: &Page) -> Option<&str> {
    if p.url.host_str() == Some("dlp.imgsrc.ru") {
        return first(
            rx!(r#"<iframe\s+src=['"](https?://imgsrc\.ru/[^'"]+)"#),
            &p.body,
        );
    }
    first(rx!(r#"(/main/warn[^'"]*over18[^'"]*)"#), &p.body)
        .or_else(|| first(rx!(r#"(/[^/'"]+/a\d+\.html\?warned=yeah)"#), &p.body))
        .or_else(|| {
            first(
                rx!(r#"href=(/[^<>"]+\?pwd=[^<>"/]*)><br><br>Continue to album"#),
                &p.body,
            )
        })
        .or_else(|| {
            first(
                rx!(r#"window\.location=['"](https?://imgsrc\.ru/[^/'"]+/[a-z0-9]+\.html[^'"]*)"#),
                &p.body,
            )
        })
}
