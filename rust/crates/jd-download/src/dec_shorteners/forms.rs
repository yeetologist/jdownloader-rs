use super::{Context, Error, Request, Step, Url, b64, first, query, rx, target};
use jd_form::{DocumentParser, FormPart, ParsedForm, form_data};
use std::sync::OnceLock;

pub(super) fn referer(f: &str) -> Option<Url> {
    Url::parse(match f {
        "adshort.co" => "https://techgeek.digital/",
        "arabplus2.co" => "http://www.figop.com/",
        "bestcash2020.com" => "https://ta.ta2deem7arbya.com/",
        "clicksfly.com" => "https://howifx.com/",
        "linkjust.com" => "https://forexrw7.com/",
        "linksly.co" => "https://en.themezon.net/",
        "sh2rt.com" => "https://nawahi1.com/",
        "short-jambo.ink" => "https://crizyman.online/",
        "shortpay.org" => "https://finance.onetimemali.com/",
        "shrinkme.click" => "https://themezon.net/",
        _ => return None,
    })
    .ok()
}
pub(super) fn validate(u: &Url, f: &str) -> Result<(), Error> {
    let p = u.path();
    let offline = match f {
        "adfoc.us" => rx!(
            r"^/(forum|support|self|user|payout|api|js|ajax|faq|1How|tickets|advertise|serve|privacy|terms)$"
        ).is_match(p),
        "adf.ly" => rx!(r"^/(link-deleted\.php|index|login|static).+").is_match(p),
        "ouo.io" | "sh.st" | "bc.vc" | "tinyurl.com" | "goo.gl" | "share.google"
        | "short.am" | "shink.me" | "ez4short.com" | "shortxlinks.com"
        | "shrink-service.it" | "gourl.us" => false,
        "swzz.xyz" if p.starts_with("/link/") || p.starts_with("/t/") => false,
        _ => !p.bytes().any(|b| b.is_ascii_uppercase() || (f != "adshort.co" && b.is_ascii_digit())),
    };
    if offline {
        Err(Error::NotFound)
    } else {
        Ok(())
    }
}

pub(super) fn expand(html: String) -> String {
    let mut extra = String::new();
    for cap in rx!(r#"data:text/javascript;base64,([^"']+)"#).captures_iter(&html) {
        if let Some(s) = cap.get(1).and_then(|m| b64(m.as_str())) {
            extra.push_str(&s);
        }
    }
    html + &extra
}
pub(super) fn refresh(s: &str) -> Option<&str> {
    first(rx!(r#"^\s*\d+\s*[,;]\s*(?:url=)?\s*['"]?([^'"<>]+)"#), s)
}
pub(super) fn check_page(html: &str, f: &str) -> Result<(), Error> {
    let widget = rx!(
        r#"(?x)g-recaptcha|h-captcha|cf-turnstile|/recaptcha/|hcaptcha\.com/|/turnstile/
        |form-captcha|data-sitekey|grecaptcha\.(?:execute|render)|hcaptcha\.render
        |turnstile\.render|grey_wizard_captcha|displayCaptcha["']?\s*:\s*true
        |captcha_shortlink["'\]]*\s*[:=]\s*["']?(?:yes|true|1)
        |["']sitekey["']\s*:|the\s+captcha\s+was\s+incorrect"#
    )
    .is_match(html);
    let configured = rx!(
        r#"captcha_type["'\]]*\s*[:=]\s*["'](?:invisible-recaptcha|recaptcha|turnstile|hcaptcha)"#
    )
    .is_match(html);
    let disabled = rx!(r#"captcha_shortlink["'\]]*\s*[:=]\s*["']?(?:no|false|0)"#).is_match(html);
    if widget || (configured && !disabled) {
        return Err(Error::CaptchaRequired);
    }
    if rx!(r"too many requests|rate limit exceeded|Questo Link Non è ancora attivo").is_match(html)
    {
        return Err(Error::RateLimited(None));
    }
    if rx!(r#"Whoops, looks like something went wrong|class=["']no-found|>link removed<"#)
        .is_match(html)
        || rx!(r">\s*(?:page not found|404 Not Found|Not Found|403 Forbidden)<|No htmlCode read")
            .is_match(html)
        || rx!(r"Sorry, there has been a problem|Sorry the page you are looking for does not exist")
            .is_match(html)
    {
        return Err(Error::NotFound);
    }
    if matches!(f, "goo.gl" | "share.google" | "tinyurl.com") {
        return Err(Error::NotFound);
    }

    Ok(())
}
pub(super) fn landing(start: &Url, dest: &Url, f: &str) -> Result<Option<Request>, Error> {
    if matches!(f, "try2link.com" | "miklpro.com")
        && start.query().is_none()
        && let Some(k) = query(dest, "k")
    {
        let s = b64(&k).ok_or(Error::Unsupported)?;
        let d = first(rx!(r"(?:^|[?&])d=([^&]+)"), &s).ok_or(Error::Unsupported)?;
        let stamp = if d.bytes().all(|b| b.is_ascii_digit()) {
            d.to_owned()
        } else {
            b64(d).ok_or(Error::Unsupported)?
        };
        if !stamp.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::Unsupported);
        }
        let mut next = start.clone();
        next.set_path(&format!("{}/", start.path()));
        next.query_pairs_mut().append_pair("d", &stamp);
        return Ok(Some(Request::get(next)));
    }
    if f == "samaa-pro.com"
        && let (Some(id), Some(done)) = (query(dest, "link"), query(dest, "done"))
    {
        let mut next = target(
            "https://sama-pro.com/2021/06/18/the-best-light-game-for-pc/",
            None,
        )?;
        next.query_pairs_mut()
            .append_pair("link", &id)
            .append_pair("done", &done);
        return Ok(Some(Request::get(next)));
    }
    Ok(None)
}

fn wait_ms(html: &str, f: &str, step: usize) -> u64 {
    let seconds = |s: Option<&str>| s.and_then(|n| n.parse::<u64>().ok()).unwrap_or_default();
    if f == "short.am" {
        return if step == 1 { 2000 } else { 6123 };
    }
    if f == "shrtfly.com" {
        return rx!(r"(?:progress_original|countdown)\s*=\s*(\d{1,2})")
            .captures_iter(html)
            .map(|c| seconds(c.get(1).map(|m| m.as_str())))
            .sum::<u64>()
            * 1001;
    }
    let n = first(
        rx!(
            r#"(?:(?:counter_value["'\]]*\s*[:=]\s*["']?)|Please Wait\s*|(?:class|id)=["']timer["'][^>]*>\s*)([0-9]{1,12})"#
        ),
        html,
    );
    n.map_or(0, |_| (seconds(n) + u64::from(f != "ez4short.com")) * 1000)
}

fn priority(form: &ParsedForm) -> u8 {
    let id = form.properties.get("id").map(String::as_str);
    if matches!(
        id,
        Some("before-captcha" | "landing" | "setc" | "skip" | "form-captcha")
    ) {
        0
    } else if form.fields.iter().any(|i| {
        matches!(
            i.field.key.as_deref(),
            Some("_Token%5Bfields%5D" | "_token" | "accessPass")
        )
    }) {
        1
    } else if id == Some("go-link")
        || form
            .action
            .as_deref()
            .is_some_and(|a| a.ends_with("/links/go"))
        || form.properties.get("name").is_some_and(|s| s == "tp")
    {
        2
    } else {
        3
    }
}
fn unquote(value: &str) -> String {
    percent_encoding::percent_decode_str(&value.replace('+', " "))
        .decode_utf8_lossy()
        .into_owned()
}
impl Context<'_> {
    pub(super) fn form(&self, u: &Url, html: &str) -> Result<Step, Error> {
        static PARSER: OnceLock<Option<DocumentParser>> = OnceLock::new();
        let parser = PARSER
            .get_or_init(|| DocumentParser::new().ok())
            .as_ref()
            .ok_or(Error::Unsupported)?;
        let forms = parser.forms(html).map_err(|_| Error::Unsupported)?;
        let form = forms
            .iter()
            .min_by_key(|form| priority(form))
            .ok_or(Error::Unsupported)?;
        let mut fields = Vec::new();
        for part in form_data(&form.fields, None) {
            let FormPart::Variable { key, value } = part else {
                return Err(Error::Unsupported);
            };
            let key = unquote(&key);
            let mut value = value.as_deref().map_or_else(String::new, unquote);
            if key == "accessPass" {
                if self.family != "gourl.us" || self.steps > 1 || u.scheme() != "https" {
                    return Err(Error::PasswordRequired);
                }
                value = self
                    .options
                    .password
                    .clone()
                    .ok_or(Error::PasswordRequired)?;
            }
            if key == "action" && value.eq_ignore_ascii_case("captcha") {
                return Err(Error::CaptchaRequired);
            }
            fields.push((key, value));
        }
        let data: Vec<_> = fields
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        self.submit(u, html, form, &data)
    }
    fn submit(
        &self,
        u: &Url,
        html: &str,
        form: &ParsedForm,
        data: &[(&str, &str)],
    ) -> Result<Step, Error> {
        let field = |k: &str| data.iter().find(|(n, _)| *n == k).map(|(_, v)| *v);
        let id = form.properties.get("id").map(String::as_str);
        if id == Some("form-captcha")
            || (self.family == "clicksfly.com" && field("alias").is_some() && self.steps > 1)
        {
            return Err(Error::CaptchaRequired);
        }
        if id == Some("landing")
            && self.family != "shortxlinks.com"
            && let Some(raw) = field("go").and_then(b64)
        {
            let next = target(&raw, None)?;
            if next.origin() != u.origin() {
                return Err(Error::Unsupported);
            }
            return Ok(Step::Next(Request::get(next)));
        }
        let mut action = form
            .action
            .as_deref()
            .map_or_else(String::new, str::to_owned);
        if self.family == "clicksfly.com"
            && let Some(url) = field("url")
        {
            action = percent_encoding::percent_decode_str(url)
                .decode_utf8_lossy()
                .into_owned();
        }
        let dest = if action.is_empty() {
            u.clone()
        } else {
            target(&action, Some(u))?
        };
        if dest.origin() != u.origin() {
            return Err(Error::Unsupported);
        }
        let go = dest.path().ends_with("/links/go")
            || id == Some("go-link")
            || field("_Token[fields]").is_some();
        if self.family == "short.es" && !go {
            return Err(Error::CaptchaRequired);
        }
        if !go
            && !matches!(
                id,
                Some("before-captcha" | "landing" | "setc" | "skip" | "init_next_up" | "form")
            )
            && !matches!(
                self.family,
                "short.am" | "sh.st" | "ez4short.com" | "clicksfly.com" | "shrtfly.com" | "ouo.io"
            )
            && !data.iter().any(|(k, _)| {
                matches!(
                    *k,
                    "accessPass" | "newwpsafelink" | "submit" | "action" | "alias" | "ad_form_data"
                )
            })
        {
            return Err(Error::Unsupported);
        }
        let ajax = go || self.family == "shrtfly.com";
        let mut req = Request::post(dest, data, ajax);
        if ajax {
            req.csrf = field("_csrfToken").map(str::to_owned);
        }
        if !go
            && form.method == jd_form::method::Method::Get
            && rx!(r#"method\s*=\s*['"]?get"#).is_match(&form.html)
        {
            if field("accessPass").is_some() {
                return Err(Error::Unsupported);
            }
            req.url.set_query(req.body.take().as_deref());
        }
        self.wait(wait_ms(html, self.family, self.steps))?;
        Ok(Step::Next(req))
    }
}
