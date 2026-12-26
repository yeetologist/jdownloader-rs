use super::{Error, File, Method, Page, Url, Web, checked, decode, first, join, rx, size};

impl File {
    pub(super) fn website(&mut self, s: &mut Web<'_>, download: bool) -> Result<(), Error> {
        if self.source.scheme() == "nxm" {
            return Err(Error::AccountRequired);
        }
        let page = checked(s.page(Method::Get, &self.source)?)?;
        let body = &page.body;
        let bytes =
            first(rx!(r"\(([0-9,]+) bytes\)"), body).and_then(|v| v.replace(',', "").parse().ok());
        match self.host {
            "nexusmods.com" => {
                let name = first(rx!(r#"<div class="header"[^>]*>([^<]+)"#), body);
                let length = first(rx!(r">\s*folder\s*</i>\s*<span>([^<]+)"), body)
                    .and_then(|v| size(v, Some(true)));
                self.metadata(name, length);
                self.info.restriction = Some(Error::AccountRequired);
            }
            "apkmirror.com" => {
                let weak = self
                    .source
                    .path()
                    .trim_end_matches('/')
                    .trim_start_matches("/apk/")
                    .trim_end_matches("-download")
                    .trim_end_matches("-apk")
                    .replace('/', "_");
                self.metadata(Some(&format!("{weak}.apk")), bytes);
                if download {
                    let href = first(
                        rx!(r#"["']([^"']+/download/?\?key=[a-f0-9]+[^"']*)["']"#),
                        body,
                    )
                    .ok_or(Error::Invalid)?;
                    s.pause(2)?;
                    let step = checked(s.page(Method::Get, &join(&page.url, &decode(href))?)?)?;
                    let media = first(
                        rx!(r#"["']([^"']*download\.php\?id=[^"']+)["']"#),
                        &step.body,
                    )
                    .ok_or(Error::Invalid)?;
                    self.media = join(&step.url, &decode(media))?;
                }
            }
            "moddb.com" => {
                if rx!(r"An error has occured|The download requested could not be found")
                    .is_match(body)
                {
                    return Err(Error::Missing);
                }
                let name = first(
                    rx!(r#"<h5>Filename</h5>.*?<span class="summary">([^<]+)"#),
                    body,
                );
                let length = bytes.or_else(|| {
                    size(
                        first(
                            rx!(r#"<h5>Size</h5>.*?<span class="summary">([^<(]+)"#),
                            body,
                        )?,
                        Some(true),
                    )
                });
                self.metadata(name, length);
                if download {
                    self.media = mirror(s, page)?;
                }
            }
            "uploadhaven.com" => {
                if rx!(r"Hotlink protection active").is_match(body) {
                    return Err(Error::Private);
                }
                if page.url.path() != self.source.path() {
                    return Err(Error::Missing);
                }
                let name = first(rx!(r#"(?:File\s*:|Download file -)\s*([^<>"]+)"#), body);
                let length = first(rx!(r"Size\s*:\s*([0-9.,]+\s*[a-z]+)"), body)
                    .and_then(|v| size(v, Some(true)));
                self.metadata(name, length);
                if download {
                    self.media = submit(s, &page)?;
                }
            }
            _ => return Err(Error::Invalid),
        }
        Ok(())
    }
}

fn mirror(s: &mut Web<'_>, mut page: Page) -> Result<Url, Error> {
    let single = first(rx!(r#"window\.open\(['"]([^"']+)"#), &page.body).map(decode);
    if let Some(id) = first(rx!(r"(?:downloads|siteareaid=|start/)([0-9]+)"), &page.body) {
        page = checked(s.page(
            Method::Get,
            &join(&page.url, &format!("/downloads/start/{id}/all"))?,
        )?)?;
    } else if let Some(path) = first(rx!(r#"attr\("href",\s*"([^"]+?)&amp;"#), &page.body) {
        page = checked(s.page(Method::Get, &join(&page.url, path)?)?)?;
    }
    let mut gated = false;
    let mut mirrors = Vec::new();
    for c in rx!(r#"Mirror provided by (FDCCDN|Mod DB(?: #\d+)?).*?<a href=["']([^"']+)"#)
        .captures_iter(&page.body)
    {
        let href = &c[2];
        if href.contains("members/register") {
            gated = true;
            continue;
        }
        let priority = match &c[1] {
            "FDCCDN" => 0,
            "Mod DB #4" => 1,
            "Mod DB #5" => 2,
            "Mod DB #6" => 3,
            "Mod DB #8" => 4,
            "Mod DB #10" => 5,
            "Mod DB #11" => 6,
            "Mod DB #13" => 7,
            _ => 8,
        };
        mirrors.push((priority, decode(href)));
    }
    if let Some((_, path)) = mirrors.into_iter().min_by_key(|v| v.0) {
        return join(&page.url, &path);
    }
    for pass in 0..2 {
        if let Some(path) = first(
            rx!(r#"(?:Click to <a href=|href=)(?:["'])(/downloads/mirror/[^"']+)"#),
            &page.body,
        )
        .or_else(|| first(rx!(r#"Click to <a href=["']([^"']+)"#), &page.body))
        {
            if !path.contains("members/register") {
                return join(&page.url, &decode(path));
            }
            gated = true;
        }
        if pass == 0
            && let Some(path) = &single
        {
            page = checked(s.page(Method::Get, &join(&page.url, path)?)?)?;
        } else {
            break;
        }
    }
    Err(if gated {
        Error::AccountRequired
    } else {
        Error::Invalid
    })
}

fn submit(s: &mut Web<'_>, page: &Page) -> Result<Url, Error> {
    let forms = jd_form::DocumentParser::new()
        .map_err(|_| Error::Invalid)?
        .forms(&page.body)
        .map_err(|_| Error::Invalid)?;
    let form = ["form-join", "form-download"]
        .iter()
        .find_map(|id| {
            forms
                .iter()
                .find(|f| f.properties.get("id").is_some_and(|v| v == id))
        })
        .ok_or(Error::Invalid)?;
    let mut target = join(&page.url, form.action.as_deref().unwrap_or(""))?;
    if target.origin() != page.url.origin() {
        return Err(Error::Invalid);
    }
    let fields = form
        .fields
        .iter()
        .filter(|f| !f.field.disabled)
        .filter_map(|f| {
            Some(format!(
                "{}={}",
                f.field.key.as_ref()?,
                f.field.value.as_deref().unwrap_or_default()
            ))
        })
        .collect::<Vec<_>>()
        .join("&");
    let wait = first(
        rx!(r#"(?:var\s*seconds\s*=|class\s*=\s*"download-timer-seconds[^"]*"\s*>)\s*([0-9]+)"#),
        &page.body,
    )
    .map_or(Ok(5), str::parse::<u64>)
    .map_err(|_| Error::Invalid)?
    .saturating_add(3);
    if wait > 60 {
        return Err(Error::Unavailable(wait));
    }
    s.pause(wait)?;
    let method = if form.method == jd_form::method::Method::Post {
        Method::Post(fields)
    } else {
        target.set_query(Some(&fields));
        Method::Get
    };
    let result = checked(s.page(method, &target)?)?;
    let path = first(
        rx!(r#"downloadFile"\)\.attr\("src",\s*"(https?[^">]+)"#),
        &result.body,
    )
    .or_else(|| {
        first(
            rx!(r#"(https?://[a-z0-9-]+\.uploadhaven\.com/[^"'<>\s]+key=[^"'<>\s]+)"#),
            &result.body,
        )
    })
    .ok_or(Error::Invalid)?;
    join(&result.url, &decode(path))
}
