use super::{
    Error, Flow, HeaderMap, HeaderValue, Host, Method, Page, Url, Value, decode, first, form,
    is_file, join, json_body, number, rx, safe_component, size, string, validate,
};
use scraper::{Html, Selector};

impl Flow<'_> {
    pub(super) fn website(&mut self, download: bool) -> Result<Option<Url>, Error> {
        let host = self.link.host;
        if host == Host::Deposit {
            for domain in [
                "dfiles.eu",
                "depositfiles.com",
                "depositfiles.org",
                "dfiles.com",
            ] {
                self.web.seed_domain(domain, "lang_current", "de");
            }
        } else if host == Host::Drop {
            self.web.seed_domain(
                self.link.url.host_str().ok_or(Error::Invalid)?,
                "language",
                "en",
            );
        }
        let mut p = self.request(Method::Get, "", &HeaderMap::new())?;
        if p.downloadable {
            return Ok(Some(p.url));
        }
        if host == Host::Mother {
            return self.mother(&p);
        }
        if host == Host::Gfy {
            return self.gfy(&p);
        }
        if host == Host::Factory {
            p.body = p.body.replace("\\\"", "\"");
            if rx!(r#""file"\s*:\s*null"#).is_match(&p.body) {
                return Err(Error::Missing);
            }
            if let Some(error) = super::api::restriction(&p.body) {
                return Err(error);
            }
        }
        let (name, bytes) = metadata(host, &p.body);
        self.info.name = name.and_then(|s| safe_component(&decode(s)));
        self.info.size = bytes.and_then(|s| size(s, Some(true)));
        if rx!(r"cf-turnstile|g-recaptcha|h-captcha").is_match(&p.body) && self.info.name.is_none()
        {
            return Err(Error::Captcha);
        }
        if !download {
            if self.info.name.is_none() && self.info.size.is_none() {
                return Err(Error::Invalid);
            }
            return Ok(None);
        }
        let raw = match host {
            Host::Factory => return self.factory(&p.body),
            Host::Alfa => return self.alfa(),
            Host::Deposit => return self.deposit(&p),
            Host::Shared => return self.shared(&p),
            Host::Easy => return self.easy(&p),
            Host::Drop => first(
                rx!(r#"class=["']hidden-link["'][^>]*data-link=["']([^"']+)"#),
                &p.body,
            ),
            _ => None,
        };
        extract(&p, raw)
    }

    fn easy(&mut self, p: &Page) -> Result<Option<Url>, Error> {
        if let Some(raw) = first(
            rx!(r#"class=["']download-link["'][^>]*href=["']([^"']+)"#),
            &p.body,
        ) {
            return extract(p, Some(raw));
        }
        let token = first(
            rx!(r#"csrf-token["']\s*content\s*=\s*["']([^"']+)"#),
            &p.body,
        )
        .ok_or(Error::Invalid)?;
        self.wait(5)?;
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-csrf-token",
            HeaderValue::from_str(token).map_err(|_| Error::Invalid)?,
        );
        let data = json_body(&self.request(
            Method::Post(String::new()),
            &format!("/{}/download/create", self.link.id),
            &headers,
        )?)?;
        if data["type"] != "success" {
            return Err(Error::Invalid);
        }
        Self::media(&data["download_link"])
    }

    fn deposit(&mut self, p: &Page) -> Result<Option<Url>, Error> {
        if let Some(raw) = deposit_url(&p.body) {
            return extract(p, Some(raw));
        }
        if let Some(pair) = first(rx!(r#"(adv_\w+=[^;'"]+);"#), &p.body)
            && let Some((name, value)) = pair.split_once('=')
        {
            self.web
                .seed_domain(p.url.host_str().ok_or(Error::Invalid)?, name, value);
        }
        let gate = self.request(
            Method::Post("gateway_result=1&asm=0".into()),
            p.url.as_str(),
            &HeaderMap::new(),
        )?;
        let fid = first(
            rx!(r#"(?:var\s+fid\s*=\s*['"]|php\?fid=)([a-z0-9]+)"#),
            &gate.body,
        )
        .ok_or(Error::Invalid)?;
        let wait = seconds(first(rx!(r"show_url\((\d+)"), &gate.body), 0)?;
        if wait > 120 {
            return Err(Error::RateLimited(wait));
        }
        let answer = self.response()?;
        self.wait(wait)?;
        self.ajax(Method::Get, &format!("/get_file.php?abspeed=0&fid={fid}"))?;
        let query = form(&[
            ("fid", fid),
            ("g-recaptcha-response", "null"),
            ("cf-turnstile-response", answer),
        ]);
        let result = self.ajax(Method::Get, &format!("/get_file.php?{query}"))?;
        if rx!(r"load_recaptcha|check_recaptcha|cf-turnstile").is_match(&result.body) {
            return Err(Error::Captcha);
        }
        extract(
            &result,
            deposit_url(&result.body)
                .or_else(|| first(rx!(r#"<form [^>]*action=["']([^"']+)"#), &result.body)),
        )
    }

    fn alfa(&mut self) -> Result<Option<Url>, Error> {
        let timer = json_body(&self.ajax(
            Method::Get,
            &format!("/download/start_timer/{}", self.link.id),
        )?)?;
        if let Some(error) = timer["html"].as_str().and_then(super::api::restriction) {
            return Err(error);
        }
        self.wait(number(&timer["timer"]).ok_or(Error::Invalid)?)?;
        let mut p = self.request(
            Method::Get,
            string(&timer["redirect_url"])?,
            &HeaderMap::new(),
        )?;
        let challenge = first(rx!(r"(g-recaptcha|cf-turnstile)"), &p.body);
        if challenge.is_some() && self.answer.is_none() {
            return Err(Error::Captcha);
        }
        if let Some((target, method)) = submission(&p, challenge, self.answer)? {
            p = self.request(method, target.as_str(), &HeaderMap::new())?;
        }
        if rx!(r"g-recaptcha|cf-turnstile").is_match(&p.body) {
            return Err(Error::Captcha);
        }
        extract(
            &p,
            first(
                rx!(r#"href=["']([^"']+)["']\s+class=["']big_button"#),
                &p.body,
            )
            .or_else(|| {
                first(
                    rx!(r#"["'](https://[^/"']+/(?:dl|download)/[^"']+)"#),
                    &p.body,
                )
            }),
        )
    }

    fn shared(&mut self, p: &Page) -> Result<Option<Url>, Error> {
        if let Some(raw) = first(rx!(r#"id=["']btnLink["']\s+href=["']([^"']+)"#), &p.body)
            && !is_file(&join(&p.url, raw)?)
        {
            return extract(p, Some(raw));
        }
        let Some(next) = first(rx!(r#"["']((?:https://[^/"']+)?/get/[^"']+)"#), &p.body) else {
            return extract(p, shared_url(&p.body));
        };
        let page = self.request(Method::Get, &decode(next), &HeaderMap::new())?;
        if page.downloadable {
            return Ok(Some(page.url));
        }
        let raw = shared_url(&page.body).ok_or(Error::Invalid)?;
        if raw.contains("linkerror.jsp") {
            return Err(Error::Missing);
        }
        self.wait(seconds(
            first(
                rx!(r#"(?:var c\s*=\s*|downloadDelayTimeSec["'][^>]*>)(\d+)"#),
                &page.body,
            ),
            20,
        )?)?;
        extract(&page, Some(raw))
    }

    fn mother(&mut self, p: &Page) -> Result<Option<Url>, Error> {
        let s = &p.body;
        if rx!(r"subscriber only|subscribers only|friends only|here's another (?:video|image) instead|only downloadable for registered users").is_match(s){return Err(Error::Account)}
        if rx!(r"video is being processed|video will be available in").is_match(s) {
            return Err(Error::Unavailable(300));
        }
        let raw=first(rx!(r#"addVariable\('file',\s*'([^']+)"#),s)
            .or_else(||first(rx!(r#"(https://[^/"]+\.motherlessmedia\.com/[^"'<> ]+-720p\.(?:mp4|flv))["']"#),s))
            .or_else(||first(rx!(r#"(https://[^/"]+\.motherlessmedia\.com/[^"'<> ]+\.(?:mp4|flv))["']"#),s))
            .or_else(||first(rx!(r#"fileurl\s*=\s*['"]([^'"]+)"#),s))
            .or_else(||first(rx!(r#"["'](https://(?:members\.motherless\.com/img/|[^/"]+\.motherless(?:media)?\.com/(?:images|dev\d+)/)[^"']+)"#),s));
        let url = join(&p.url, &decode(raw.ok_or(Error::Invalid)?))?;
        let ext = first(rx!(r"(\.[a-z0-9]{2,5})$"), url.path()).unwrap_or(".jpg");
        let id = &self.link.id;
        let title = first(rx!(r#"media-meta-title["']>\s*<h1>([^<]+)"#), s).map(decode);
        let name = match title {
            Some(t) if t.to_ascii_lowercase().ends_with(ext) => t,
            Some(t) if !t.eq_ignore_ascii_case(id) => format!("{t}_ {id}{ext}"),
            _ => format!("{id}{ext}"),
        };
        self.info.name = safe_component(&name);
        Ok(Some(url))
    }

    fn gfy(&mut self, p: &Page) -> Result<Option<Url>, Error> {
        let id = &self.link.id;
        if let Some(raw) = first(
            rx!(r#"type=["']application/ld\+json["'][^>]*>(.*?)</script>"#),
            &p.body,
        ) {
            let data: Value = serde_json::from_str(raw).map_err(|_| Error::Invalid)?;
            let published = string(&data["datePublished"])?
                .split('T')
                .next()
                .ok_or(Error::Invalid)?;
            let author = string(&data["author"])?;
            let title = data["headline"]
                .as_str()
                .unwrap_or("")
                .split("Porn GIF")
                .next()
                .unwrap_or("")
                .trim();
            let suffix = if title.is_empty() || title.eq_ignore_ascii_case(id) {
                String::new()
            } else {
                format!(" - {title}")
            };
            let mut url =
                Url::parse(string(&data["video"]["contentUrl"])?).map_err(|_| Error::Invalid)?;
            validate(self.link.host, &url)?;
            if let Some(stem) = url.path().strip_suffix(".mp4") {
                let mut webm = url.clone();
                webm.set_path(&format!("{stem}.webm"));
                let probe = self.web.page(Method::Get, &webm)?;
                if probe.downloadable {
                    url = probe.url;
                }
            }
            let ext = if rx!(r"\.webm$").is_match(url.path()) {
                "webm"
            } else {
                "mp4"
            };
            self.info.name = safe_component(&format!("{published}_{author} - {id}{suffix}.{ext}"));
            Ok(Some(url))
        } else {
            let (_, s) = p
                .body
                .split_once("___INITIAL_STATE__")
                .ok_or(Error::Missing)?;
            let author = first(rx!(r#""author"\s*:\s*"([^"]+)""#), s).ok_or(Error::Missing)?;
            self.info.name = safe_component(&format!("{author} - {id}.webm"));
            self.info.size =
                first(rx!(r#""webmSize"\s*:\s*"?(\d+)"#), s).and_then(|n| n.parse().ok());
            extract(p, first(rx!(r#""webmUrl"\s*:\s*"([^"]+)""#), s))
        }
    }
}

fn seconds(value: Option<&str>, default: u64) -> Result<u64, Error> {
    value
        .map_or(Ok(default), str::parse)
        .map_err(|_| Error::Invalid)
}
fn extract(p: &Page, raw: Option<&str>) -> Result<Option<Url>, Error> {
    Ok(Some(join(
        &p.url,
        &decode(raw.ok_or(Error::Invalid)?).replace("\\/", "/"),
    )?))
}
fn deposit_url(s: &str) -> Option<&str> {
    first(
        rx!(r#"class=["']download_url["']>\s*<a href=["']([^"']+)"#),
        s,
    )
    .or_else(|| first(rx!(r#"["']((?:https:)?//[^/"']+/auth[^"']+)"#), s))
}
fn shared_url(s: &str) -> Option<&str> {
    first(
        rx!(r#"(?:linkShowD3[^>]*href|jsDirectDownloadLink["']\s+value)=["']([^"']+)"#),
        s,
    )
    .or_else(|| {
        first(
            rx!(r#"href=["']([^"']+)["']\s+class=["'](?:linkShowD3|dbtn nt gaClick)"#),
            s,
        )
    })
    .or_else(|| {
        first(
            rx!(r#"value=["'](https://dc\d+\.[^/]+/download/[^"']+)"#),
            s,
        )
    })
}

fn submission(
    p: &Page,
    challenge: Option<&str>,
    answer: Option<&str>,
) -> Result<Option<(Url, Method)>, Error> {
    let html = Html::parse_document(&p.body);
    let forms = Selector::parse("form").map_err(|_| Error::Invalid)?;
    let send = Selector::parse("[value=send]").map_err(|_| Error::Invalid)?;
    let fields = Selector::parse("input[name]:not([disabled])").map_err(|_| Error::Invalid)?;
    let Some(node) = html
        .select(&forms)
        .find(|f| f.select(&send).next().is_some())
    else {
        return Ok(None);
    };
    let mut url = p
        .url
        .join(node.attr("action").unwrap_or(""))
        .map_err(|_| Error::Invalid)?;
    let mut pairs = Vec::new();
    for field in node.select(&fields) {
        if let Some(name) = field.attr("name") {
            pairs.push((name, field.attr("value").unwrap_or("")));
        }
    }
    if let Some(kind) = challenge {
        let key = if kind == "cf-turnstile" {
            "cf-turnstile-response"
        } else {
            "g-recaptcha-response"
        };
        pairs.retain(|(name, _)| *name != key);
        pairs.push((key, answer.ok_or(Error::Captcha)?));
    }
    let method = if node
        .attr("method")
        .is_some_and(|m| m.eq_ignore_ascii_case("post"))
    {
        Method::Post(form(&pairs))
    } else {
        url.query_pairs_mut().extend_pairs(pairs);
        Method::Get
    };
    Ok(Some((url, method)))
}

fn metadata(host: Host, s: &str) -> (Option<&str>, Option<&str>) {
    match host {
        Host::Alfa => (
            first(rx!(r#"st_file_name["']\s+title=["']([^"']+)"#), s),
            first(rx!(r#"class=["']size["']>([^<]+)"#), s),
        ),
        Host::Deposit => (
            first(
                rx!(r#"(?:Dateiname|File name):\s*<b title\s*=\s*["']([^"']+)"#),
                s,
            ),
            first(rx!(r"(?:Datei Gr[^<]*sse|File size):\s*<b>\s*([^<]+)"), s),
        ),
        Host::Factory => (
            first(rx!(r#""disp_filename"\s*:\s*"([^"]+)""#), s),
            first(rx!(r#""size"\s*:\s*"?(\d+)"#), s),
        ),
        Host::Shared => (
            first(
                rx!(r#"(?:fileNameText(?:Span)?|fileName light-blue lucida f24)["']>([^<]+)"#),
                s,
            )
            .or_else(|| {
                first(
                    rx!(r#"(?:og:title["']\s+content|data-cp-fileName)=["']([^"']+)"#),
                    s,
                )
            })
            .or_else(|| first(rx!(r"<title>([^<]+?) - (?:MP3 Download|4shared\.com)"), s)),
            first(
                rx!(r#"(?:title=["']Size: |finforight lgraybox[^>]*>)([^"'<>]+)"#),
                s,
            ),
        ),
        Host::Drop => (
            first(rx!(r#""Download file ([^"]+)""#), s)
                .or_else(|| first(rx!(r#"document\.title\s*=\s*"([^"]+)"#), s)),
            first(rx!(r#"font-size:70%;["']>([^<]+)"#), s),
        ),
        Host::Easy => (
            first(rx!(r#"filebox-title mb-1["']>([^<]+)"#), s),
            first(rx!(r"File size\s*:?\s*</strong>\s*([^<]+)"), s),
        ),
        _ => (None, None),
    }
}
