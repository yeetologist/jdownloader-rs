use crate::{
    crawl::{Entry, Error, Options, Output, parse_http_url},
    hostweb::{
        Api, Method, Net, Page, Scope, Session,
        text::{decode, first, rx, safe_component},
    },
    providers::on_domain,
};
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use serde_json::{Value, json};
use std::collections::HashSet;
use url::Url;

mod html;
mod media;
mod routes;
mod social;
#[cfg(test)]
mod tests;
pub use routes::{ALL_DOMAINS, canonical, is_container, link_id, site_host};
pub const LOOPBACK_VAR: &str = "JD_DEC_PACK_01_ALLOW_LOOPBACK";
type Web<'a> = Session<'a, dyn Api + 'a>;
type Result<T> = std::result::Result<T, Error>;

fn parse(raw: &str) -> Result<Url> {
    parse_http_url(raw, None).ok_or(Error::Protocol)
}
fn param(u: &Url, key: &str) -> Option<String> {
    u.query_pairs()
        .find(|(k, v)| k == key && !v.is_empty())
        .map(|(_, v)| v.into_owned())
}
fn rows(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
fn state(raw: &str) -> Option<Value> {
    serde_json::Deserializer::from_str(raw.trim_start())
        .into_iter()
        .next()?
        .ok()
}
fn checked(p: Page) -> Result<Page> {
    match p.status {
        404 | 410 => Err(Error::NotFound),
        401 => Err(Error::AccountRequired),
        429 => Err(Error::RateLimited(None)),
        _ if rx!(r#"(?i)geo_blocked"?:true|geoblocked|not available in your country"#)
            .is_match(&p.body) =>
        {
            Err(Error::Restricted)
        }
        403 | 451 => Err(Error::Restricted),
        _ if p.url.path().starts_with("/login")
            || p.url.path().starts_with("/tour/sfw")
            || p.body.contains("login_required") =>
        {
            Err(Error::AccountRequired)
        }
        _ if rx!(
            r#"captcha_required|g-recaptcha-response|hcaptcha-form|recaptcha-form|cf-turnstile"#
        )
        .is_match(&p.body) =>
        {
            Err(Error::CaptchaRequired)
        }
        _ if rx!(r#"password_required|type=["']password["']"#).is_match(&p.body) => {
            Err(Error::PasswordRequired)
        }
        200..=299 => Ok(p),
        _ => Err(Error::Protocol),
    }
}
fn get(web: &mut Web<'_>, u: &Url) -> Result<Page> {
    checked(web.page(Method::Get, u)?)
}
struct List<'a> {
    source: &'a Url,
    options: &'a Options,
    title: Option<String>,
    items: Vec<Entry>,
    seen: HashSet<Url>,
}
impl List<'_> {
    fn full(&self) -> bool {
        self.items.len() >= self.options.max_items
    }
    fn title(&mut self, name: Option<&str>) {
        if let Some(t) = name.and_then(|s| safe_component(&decode(s))) {
            self.title = Some(t);
        }
    }
    fn add(&mut self, raw: &str, name: Option<&str>) {
        if self.full() {
            return;
        }
        let Some(u) = parse_http_url(raw, Some(self.source)) else {
            return;
        };
        if u.port().is_some()
            || !u.host_str().is_some_and(public_host)
            || !self.seen.insert(u.clone())
        {
            return;
        }
        self.items.push(
            Entry::new(u)
                .with_name(name.map(decode))
                .with_referer(Some(self.source.clone())),
        );
    }
    fn finish(self, result: Result<()>) -> Result<Output> {
        if self.items.is_empty() {
            result?;
            return Err(Error::Empty);
        }
        if result == Err(Error::Cancelled) {
            return Err(Error::Cancelled);
        }
        let items = self
            .items
            .into_iter()
            .map(|e| {
                e.with_package(self.title.clone())
                    .with_subdir(self.title.clone())
            })
            .collect();
        Ok(Output::finish(self.title, items, self.options.max_items).with_partial(result.err()))
    }
}
pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output> {
    let net = Net::new(Scope {
        label: "dec_pack_01",
        loopback_var: LOOPBACK_VAR,
        media: routes::allowed,
        plain_media: false,
    })?;
    run(url, options, cancel, &net)
}
fn public_host(h: &str) -> bool {
    h.contains('.')
        && !on_domain(h, "local")
        && !on_domain(h, "localhost")
        && h.parse::<std::net::IpAddr>().is_err()
}
fn data(s: &str) -> Result<Value> {
    state(s).ok_or(Error::Protocol)
}
fn api(web: &mut Web<'_>, raw: &str) -> Result<Value> {
    data(&get(web, &parse(raw)?)?.body)
}
fn post(web: &mut Web<'_>, raw: &str, body: &Value) -> Result<Value> {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    if raw.starts_with("https://player.digiflix.video/") {
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://www.adultempire.com"),
        );
    }
    data(
        &checked(web.page_with_headers(Method::Post(body.to_string()), &parse(raw)?, &headers)?)?
            .body,
    )
}
fn og(s: &str) -> Option<&str> {
    first(
        rx!(r#"(?i)property=["']og:title["']\s+content=["']([^"']+)"#),
        s,
    )
}
impl List<'_> {
    fn sized(&mut self, url: &str, name: &str, size: Option<u64>) {
        let before = self.items.len();
        self.add(url, Some(name));
        if let Some(e) = self.items.get_mut(before) {
            e.size = size;
        }
    }
    fn matches(&mut self, s: &str, re: &crate::hostweb::text::Pattern) {
        for c in re.captures_iter(s) {
            if self.full() {
                break;
            }
            if let Some(m) = c.get(1) {
                self.add(m.as_str(), None);
            }
        }
    }
}
fn run(url: &Url, options: &Options, cancel: &CancelToken, net: &dyn Api) -> Result<Output> {
    let site = site_host(url).ok_or(Error::InvalidUrl)?;
    let mut u = canonical(url).ok_or(Error::InvalidUrl)?;
    u.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    let scope: fn(&str) -> bool = match site {
        "audionow.de" => |h| {
            matches!(
                h,
                "audionow.de" | "www.audionow.de" | "plus.rtl.de" | "auth.rtl.de"
            )
        },
        "app.frame.io" => |h| h == "api.frame.io",
        "bdsmlr.com" => |h| h == "api-prod.bdsmlr.com",
        "adultempire.com" => |h| {
            matches!(
                h,
                "adultempire.com" | "www.adultempire.com" | "player.digiflix.video"
            )
        },
        "areena.yle.fi" => {
            |h| on_domain(h, "yle.fi") || matches!(h, "www.kaltura.com" | "cdnapi.kaltura.com")
        }
        _ => routes::allowed,
    };
    let mut web = Session::new(net, Some(cancel), scope);
    web.check()?;
    if options.max_items == 0 || options.max_pages == 0 {
        return Err(Error::Empty);
    }
    let mut out = List {
        source: &u,
        options,
        title: None,
        items: Vec::new(),
        seen: HashSet::new(),
    };
    let result = match site {
        "app.frame.io" => media::frame(&mut web, &mut out),
        "bdsmlr.com" => social::blog(&mut web, &mut out),
        "bangbrosold.com" if u.path().starts_with("/product/") => Err(Error::AccountRequired),
        "badoinkvr.com" | "bentbox.co" => Err(Error::AccountRequired),
        "adultdb.io"
            if rx!(r"wp-admin|wp-includes|wp-json|wp-content|about-us|feed").is_match(u.path()) =>
        {
            Err(Error::NotFound)
        }
        "ally.sh" | "amateurgalore.net" => html::redirect(&web, &mut out),
        "avxhome.st" if u.path().starts_with("/go/") => html::redirect(&web, &mut out),
        "aventertainments.com" | "alphatv.gr" if host_link(site, &u) => {
            out.add(u.as_str(), None);
            Ok(())
        }
        "adultempire.com" => social::empire(&mut web, &mut out),
        _ => {
            let page = if site == "archivebate.com" {
                let id = u.path().rsplit('/').next().ok_or(Error::InvalidUrl)?;
                get(
                    &mut web,
                    &parse(&format!("https://archivebate.com/watch/{id}"))?,
                )?
            } else {
                get(&mut web, &u)?
            };
            if page.downloadable {
                out.add(page.url.as_str(), None);
                Ok(())
            } else {
                html::extract(site, &mut web, &mut out, &page)
            }
        }
    };
    web.check()?;
    out.finish(result)
}

fn host_link(site: &str, u: &Url) -> bool {
    if site == "alphatv.gr" {
        return u.query().is_some();
    }
    rx!(r"/(?:newdlsample\.aspx.+\.mp4|ppv/(?:new_detail\.aspx\?ProID=\d+|Download\.aspx\?.+))")
        .is_match(u.as_str())
}
