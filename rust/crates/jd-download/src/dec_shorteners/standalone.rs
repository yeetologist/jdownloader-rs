use super::{Context, Error, Request, Step, Url, Value, b64, first, query, rx, target};
use crate::hostweb::text::decode;

pub(super) fn embedded(u: &Url, f: &str) -> Option<Result<Url, Error>> {
    let raw = match f {
        "try2link.com" | "uii.io" if u.path() == "/full" => b64(&query(u, "url")?),
        "ouo.io" => {
            let value = query(u, "s").or_else(|| query(u, "cr"))?;
            if value.starts_with("http") {
                Some(value)
            } else {
                b64(&value)
            }
        }
        "adf.ly" if u.path().starts_with("/redirecting/") => {
            b64(u.path().strip_prefix("/redirecting/")?)
        }
        "adf.ly" | "bc.vc" => {
            let value = first(rx!(r"^//?\d+/(.+)$"), &u[url::Position::BeforePath..])?;
            let link = if value.starts_with("http") {
                value.to_owned()
            } else {
                format!("http://{value}")
            };
            let dest = target(&link, None).ok()?;
            if !dest.host_str()?.contains('.')
                || super::route(&dest).is_some_and(|(_, family)| family == f)
            {
                return None;
            }
            return Some(Ok(dest));
        }
        _ => return None,
    };
    Some(raw.ok_or(Error::Unsupported).and_then(|s| target(&s, None)))
}

fn ysmm(encoded: &str) -> Result<Url, Error> {
    let mut seq: Vec<_> = encoded
        .bytes()
        .step_by(2)
        .chain(encoded.bytes().skip(1).step_by(2).rev())
        .collect();
    let mut digits = seq.iter_mut().filter(|b| b.is_ascii_digit());
    while let (Some(a), Some(b)) = (digits.next(), digits.next()) {
        let xor = *a ^ *b;
        if xor < 10 {
            *a = b'0' + xor;
        }
    }
    let s = b64(std::str::from_utf8(&seq).map_err(|_| Error::Unsupported)?)
        .ok_or(Error::Unsupported)?;
    let pos = s.find("http").ok_or(Error::Unsupported)?;
    target(s.get(pos..s.len() - pos).ok_or(Error::Unsupported)?, None)
}

fn random(n: u32) -> Result<u32, Error> {
    Ok(getrandom::u32().map_err(|_| Error::Io)? % n)
}
fn bc_request(u: &Url, html: &str) -> Result<Request, Error> {
    let token = first(rx!(r#"let\s+tkn\s*=\s*['"]([^'"]+)"#), html).ok_or(Error::Unsupported)?;
    let xyz =
        first(rx!(r#"let\s+xyz\s*=\s*['"]([a-f0-9]{32})"#), html).ok_or(Error::Unsupported)?;
    let time = format!(
        "{},{}:{}.{},{}.{}:{}",
        random(1000)?,
        random(1000)?,
        random(1000)?,
        random(10000)?,
        random(1000)?,
        random(10000)?,
        random(10000)?
    );
    let mut url = target("/ln.php", Some(u))?;
    url.query_pairs_mut()
        .append_pair("wds", xyz)
        .append_pair("time", &time);
    Ok(Request::post(
        url,
        &[
            ("xdf[afg]", &random(300)?.to_string()),
            ("xdf[bfg]", &random(10000)?.to_string()),
            ("xdf[cfg]", &random(10000)?.to_string()),
            ("xdf[jki]", token),
            ("xdf[dfg]", &random(10000)?.to_string()),
            ("xdf[efg]", &random(10000)?.to_string()),
            ("ojk", "jfhg"),
        ],
        true,
    ))
}
fn json(u: &Url, j: &Value, f: &str) -> Result<Step, Error> {
    if j["error"] == true {
        return Err(Error::Unsupported);
    }
    if f == "shrtfly.com" {
        if j["error"].is_string() {
            return Err(Error::NotFound);
        }
        let data = &j["data"];
        if let Some(raw) = data["final"].as_str().filter(|s| !s.is_empty()) {
            return Ok(Step::Done(target(raw, None)?));
        }
        let next = target(data["next_page"].as_str().map_or("/null", |s| s), Some(u))?;
        if next.origin() != u.origin() {
            return Err(Error::Unsupported);
        }
        return Ok(Step::Next(Request::post(
            next,
            &[(
                "speed_token",
                data["speed_token"].as_str().ok_or(Error::Unsupported)?,
            )],
            true,
        )));
    }
    let raw = match f {
        "bc.vc" => j.pointer("/message/url"),
        "shrink-service.it" => {
            if j["0"].is_null() && j["settings"]["rv2pk"].is_string() {
                return Err(Error::CaptchaRequired);
            }
            if j["0"]["destination"].is_null() && j["0"]["userid"].is_null() {
                return Err(Error::NotFound);
            }
            j.pointer("/0/destination")
        }
        "sh.st" => j.get("destinationUrl"),
        _ => j.get("url"),
    }
    .and_then(Value::as_str)
    .ok_or(Error::Unsupported)?;
    if raw.is_empty() {
        return Err(Error::Empty);
    }
    let dest = target(&decode(raw), None)?;
    if f == "bc.vc"
        && let Some(cr) = query(&dest, "cr")
    {
        return Ok(Step::Done(target(
            &b64(&cr).ok_or(Error::Unsupported)?,
            None,
        )?));
    }
    Ok(Step::Done(dest))
}

impl Context<'_> {
    fn shorte(&self, u: &Url, html: &str) -> Result<Step, Error> {
        if let Some(raw) = first(rx!(r#"destinationUrl["']?\s*:\s*['"]([^'"]+)"#), html) {
            return Ok(Step::Done(target(raw, None)?));
        }
        if let (Some(cb), Some(id)) = (
            first(rx!(r#"callbackUrl["']?\s*:\s*['"]([^'"]+)"#), html),
            first(rx!(r#"sessionId["']?\s*:\s*['"]([^'"]+)"#), html),
        ) {
            let next = target(cb, Some(u))?;
            if next.origin() != u.origin() {
                return Err(Error::Unsupported);
            }
            let secs = first(rx!(r#"seconds["']?\s*:\s*["']?(\d+)"#), html)
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(5);
            self.wait(secs.saturating_mul(1001))?;
            return Ok(Step::Next(Request::post(
                next,
                &[
                    ("adSessionId", id),
                    ("callback", &format!("reqwest_{:010}", random(u32::MAX)?)),
                ],
                true,
            )));
        }
        if self.steps == 1 && !html.contains("<form") && !html.contains("BROWSER VERIFICATION") {
            let mut next = u.clone();
            if query(u, "r").is_none() {
                next.query_pairs_mut().append_pair("r", "");
            }
            return Ok(Step::Next(Request::post(next, &[], false)));
        }
        self.form(u, html)
    }
    fn shrink(&self, u: &Url) -> Result<Step, Error> {
        let base = target("https://adshnk.com/", None)?;
        let uri = target(
            u.path().strip_prefix("/btn/").unwrap_or_else(|| u.path()),
            Some(&base),
        )?;
        let cookies = self.jar.header_for(u);
        let value = cookies
            .as_ref()
            .and_then(|v| v.to_str().ok())
            .and_then(|s| {
                s.split(';')
                    .find_map(|p| p.trim().strip_prefix("cookie_bypass_v1="))
            })
            .map_or("false", |v| v);
        let mut req = Request::post(
            target("https://www.shrink-service.it/v3/api/prototype/init", None)?,
            &[
                ("req", "init"),
                ("uri", uri.as_str()),
                ("cookie_bypass_v1", value),
            ],
            false,
        );
        req.referer = Some(base);
        Ok(Step::Next(req))
    }
    fn adfly(&self, start: &Url, u: &Url, html: &str) -> Result<Step, Error> {
        if let Some(raw) = first(rx!(r#"\bysmm\s*=\s*['"]([^'"]+)"#), html) {
            return self.follow(start, u, ysmm(raw)?);
        }
        if let Some(raw) = first(
            rx!(r#"(?:\bzzz\s*=\s*|\.attr\(['"]href['"],\s*)['"](https?[^'"]+)"#),
            html,
        ) {
            return self.follow(start, u, target(raw, None)?);
        }
        if u.path() == "/shortener/go"
            && let Some(raw) = first(rx!(r#"(https?://[^'"<>\s]+)"#), html)
        {
            return Ok(Step::Done(target(raw, None)?));
        }
        if rx!(r#"countdown\s*=\s*['"]?7\b"#).is_match(html)
            && rx!(r#"easyUrl\s*=\s*['"]?false"#).is_match(html)
            && let Some(zzz) = first(rx!(r#"zzz\s*=\s*['"]?([\d,.]+)"#), html)
        {
            return Ok(Step::Next(Request::post(
                target("/shortener/go", Some(u))?,
                &[("zzz", zzz)],
                false,
            )));
        }
        Err(Error::Unsupported)
    }
    fn landing_page(&mut self, start: &Url, u: &Url, html: &str) -> Result<Option<Request>, Error> {
        if self.family == "shrinkme.click" {
            let id = start.path().trim_matches('/');
            if html.contains("getRandomLink()") && u == start {
                self.jar.set_domain("themezon.net", "tp", id);
                let mut next = target("https://themezon.net/link.php", None)?;
                next.query_pairs_mut().append_pair("link", id);
                return Ok(Some(Request::get(next)));
            }
            if u.host_str() == Some("themezon.net") {
                for cap in rx!(r#"<a\s+href=["']([^'"]+)"#).captures_iter(html) {
                    if let Some(url) = cap.get(1).and_then(|m| target(m.as_str(), Some(u)).ok())
                        && url.origin() == start.origin()
                        && url.path() == start.path()
                    {
                        return Ok(Some(Request::get(url)));
                    }
                }
            }
        }
        if self.family == "ez4short.com" {
            if let Some(c) = rx!(r"Step:\s*(\d+)/(\d+)").captures(html)
                && let (Ok(step), Ok(end)) = (c[1].parse::<u32>(), c[2].parse::<u32>())
                && step < end
                && step <= 10
                && let Some(key) = first(rx!(r#"el\.name\s*=\s*["'](validator\d+)"#), html)
            {
                if let Some(n) = first(rx!(r"startingSeconds\s*=\s*(\d+)"), html)
                    .and_then(|n| n.parse::<u32>().ok())
                {
                    self.wait((u64::from(n) * 33 / 100 + 5) * 1000)?;
                }
                return Ok(Some(Request::post(u.clone(), &[(key, "true")], false)));
            }
            if let Some(raw) = first(
                rx!(r#"Please\s*<a href=["']([^"']+)["']>\s*click here"#),
                html,
            ) {
                let next = target(raw, Some(u))?;
                if next.origin() != u.origin() {
                    return Err(Error::Unsupported);
                }
                return Ok(Some(Request::get(next)));
            }
        }
        Ok(None)
    }
    pub(super) fn page(&mut self, start: &Url, u: &Url, html: &str) -> Result<Step, Error> {
        if let Ok(j) = serde_json::from_str::<Value>(html) {
            return json(u, &j, self.family);
        }
        if let Some(req) = self.landing_page(start, u, html)? {
            return Ok(Step::Next(req));
        }
        if self.family == "samaa-pro.com" && u.host_str() == Some("sama-pro.com") {
            let mut next = start.clone();
            next.query_pairs_mut().append_pair(
                "done",
                first(rx!(r"done=(\d+)"), html).ok_or(Error::Unsupported)?,
            );
            return Ok(Step::Next(Request::get(next)));
        }
        if let Some(raw) = first(
            rx!(r#"<meta\b[^>]*content=["']\s*\d+;\s*url=([^"']+)"#),
            html,
        ) {
            return self.follow(start, u, target(raw, Some(u))?);
        }
        if let Some(raw) = first(
            rx!(
                r#"(?:(?:window|top|self)\.location(?:\.href)?\s*(?:=|\.replace\()|link\.href\s*=)\s*["']([^"']+)"#
            ),
            html,
        ) {
            let mut dest = target(raw, Some(u))?;
            if matches!(self.family, "ez4short.com" | "shrinkme.click")
                && let Some(url) = query(&dest, "url")
            {
                dest = target(&url, None)?;
            }
            return self.follow(start, u, dest);
        }
        let link = first(
            rx!(
                r#"<a\b[^>]*href\s*=\s*["']([^"']+)["'][^>]*>\s*(?:Get\s*Link|Continue|skip advert)\b"#
            ),
            html,
        );
        let button = match self.family {
            "ouo.io" => first(
                rx!(r#"href=["']([^"']+)["'][^>]*id=["']btn-main["']"#),
                html,
            ),
            "ez4short.com" => first(rx!(r#"href=["']([^"']+)["'][^>]*id=["']go_d2["']"#), html),
            "swzz.xyz" => first(
                rx!(
                    r#"href=["']([^"']+)["'][^>]*(?:class=["']btn-wrapper link["']|role=["']button["'])"#
                ),
                html,
            ),
            _ if html.contains("('clickable').click()") => first(
                rx!(r#"href=["']([^"']+)["'][^>]*id=["']clickable["']"#),
                html,
            ),
            _ => None,
        };
        if let Some(raw) = link.or(button) {
            return self.follow(start, u, target(raw, Some(u))?);
        }
        self.provider_page(start, u, html)
    }
    fn provider_page(&mut self, start: &Url, u: &Url, html: &str) -> Result<Step, Error> {
        match self.family {
            "adf.ly" => return self.adfly(start, u, html),
            "sh.st" => return self.shorte(u, html),
            "shrink-service.it" => return self.shrink(u),
            "bc.vc" => {
                self.jar
                    .set_domain(u.host_str().ok_or(Error::InvalidUrl)?, "_kei_", "1");
                return Ok(Step::Next(bc_request(u, html)?));
            }
            "adfoc.us" => {
                let raw = first(rx!(r#"click_url\s*=\s*["']([^"']+)"#), html)
                    .or_else(|| first(rx!(r#"(https?://adfoc\.us/serve/click/\?[^'"<> ]+)"#), html))
                    .ok_or(Error::Unsupported)?;
                let dest = target(raw, Some(u))?;
                if dest.host_str() != u.host_str() {
                    return Ok(Step::Done(dest));
                }
                return Ok(Step::Next(Request {
                    ajax: true,
                    ..Request::get(dest)
                }));
            }
            "gourl.us" => {
                if let Some(frame) = first(
                    rx!(r#"<frame\s+[^>]*src=["'](interstitualAdTop\.php\?url=\d+)"#),
                    html,
                ) {
                    return Ok(Step::Next(Request::get(target(frame, Some(u))?)));
                }
            }
            "swzz.xyz" => {
                if let Some(raw) = first(rx!(r#"var\s+link\s*=\s*["']([^'"]+)"#), html) {
                    return Ok(Step::Done(target(raw, None)?));
                }
            }
            "shortxlinks.com" => {
                if let Some(raw) = first(
                    rx!(r#"window\.open\(['"]([^'"]+\?safelink_redirect=[^'"]+)"#),
                    html,
                ) {
                    if let Some(s) = first(rx!(r"wpsafelinkCount\s*=\s*(\d{1,2})"), html)
                        .and_then(|s| s.parse::<u64>().ok())
                    {
                        self.wait(s * 1000)?;
                    }
                    return self.follow(start, u, target(raw, Some(u))?);
                }
            }
            "shink.me" => {
                if let Some(raw) = first(
                    rx!(r#"<a class=["']\s*btn btn-primary\s*["'] href=["']([^"']+)"#),
                    html,
                ) {
                    return Ok(Step::Done(target(raw, None)?));
                }
            }
            _ => {}
        }
        self.form(u, html)
    }
}
