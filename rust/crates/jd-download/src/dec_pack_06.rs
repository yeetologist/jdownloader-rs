use crate::{
    crawl::{Entry, Error, Options, Output, parse_http_url, referer_headers},
    hostweb::{
        Api, Method, Net, Scope, Session, read_text, redirect,
        text::{Pattern, decode, first, rx, safe_component, size},
    },
    providers::on_domain,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use serde_json::{Value, json};
use std::collections::HashSet;
use url::Url;

mod cloud;
mod media;
mod pages;
mod routes;
#[cfg(test)]
mod tests;
pub use routes::{ALL_DOMAINS, canonical, is_container, link_id, site_host};
pub const LOOPBACK_VAR: &str = "JD_DEC_PACK_06_ALLOW_LOOPBACK";
type Result<T> = std::result::Result<T, Error>;
type Web<'a> = Session<'a, dyn Api + 'a>;

fn public(h: &str) -> bool {
    h.contains('.')
        && !on_domain(h, "localhost")
        && !on_domain(h, "local")
        && !h.contains(':')
        && h.parse::<std::net::IpAddr>().is_err()
}
fn parse(raw: &str) -> Result<Url> {
    parse_http_url(raw, None)
        .filter(|u| u.port().is_none() && u.host_str().is_some_and(public))
        .ok_or(Error::Protocol)
}
fn data(raw: &str) -> Result<Value> {
    serde_json::Deserializer::from_str(raw.trim_start())
        .into_iter()
        .next()
        .and_then(std::result::Result::ok)
        .ok_or(Error::Protocol)
}
fn rows(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
fn field(v: &Value) -> Result<&str> {
    v.as_str().filter(|s| !s.is_empty()).ok_or(Error::Protocol)
}
fn decoded(s: &str) -> String {
    percent_encoding::percent_decode_str(s)
        .decode_utf8_lossy()
        .into_owned()
}
fn base64(s: &str) -> Option<String> {
    String::from_utf8(STANDARD.decode(decoded(s)).ok()?).ok()
}
fn checked(status: u16, s: String) -> Result<String> {
    match status {
        404 | 410 => Err(Error::NotFound),
        429 => Err(Error::RateLimited(None)),
        401 => Err(Error::AccountRequired),
        _ if rx!(
            r#"captcha_required|captcha_v[23]|g-recaptcha["' ]|cirlecaptcha\.php|sitekey\s*:"#
        )
        .is_match(&s) =>
        {
            Err(Error::CaptchaRequired)
        }
        _ if rx!(r#"password_required|password is required|type=["']password["']"#)
            .is_match(&s) =>
        {
            Err(Error::PasswordRequired)
        }
        _ if s.contains("login_required") => Err(Error::AccountRequired),
        403 | 451 => Err(Error::Restricted),
        200..=299 => Ok(s),
        _ => Err(Error::Protocol),
    }
}
fn request(w: &mut Web<'_>, url: &str, method: Method, headers: &HeaderMap) -> Result<String> {
    let p = w.page_with_headers(method, &parse(url)?, headers)?;
    checked(p.status, p.body)
}
fn get(w: &mut Web<'_>, url: &str) -> Result<String> {
    request(w, url, Method::Get, &HeaderMap::new())
}
struct List<'a> {
    source: &'a Url,
    options: &'a Options,
    title: Option<String>,
    items: Vec<Entry>,
    seen: HashSet<Url>,
    referer: Url,
}
impl List<'_> {
    fn full(&self) -> bool {
        self.items.len() >= self.options.max_items
    }
    fn title(&mut self, t: Option<&str>) {
        self.title = t.and_then(|s| safe_component(&decode(s)));
    }
    fn last(&self) -> &str {
        self.source
            .path()
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or_default()
    }
    fn add(&mut self, raw: &str, name: Option<&str>) -> Option<&mut Entry> {
        if self.full() {
            return None;
        }
        let u = parse_http_url(raw, Some(self.source))?;
        if u.port().is_some() || !u.host_str().is_some_and(public) || !self.seen.insert(u.clone()) {
            return None;
        }
        self.items.push(
            Entry::new(u)
                .with_name(name.map(decode))
                .with_referer(Some(self.referer.clone()))
                .with_package(self.title.clone())
                .with_subdir(self.title.clone()),
        );
        self.items.last_mut()
    }
    fn matches(&mut self, s: &str, re: &Pattern) {
        for c in re.captures_iter(s) {
            if self.full() {
                break;
            }
            self.add(&c[1], None);
        }
    }
    fn finish(self, r: Result<()>) -> Result<Output> {
        if self.items.is_empty() {
            r?;
            return Err(Error::Empty);
        }
        if r == Err(Error::Cancelled) {
            return Err(Error::Cancelled);
        }
        Ok(Output::finish(self.title, self.items, self.options.max_items).with_partial(r.err()))
    }
}

pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output> {
    let net = Net::new(Scope {
        label: "dec_pack_06",
        loopback_var: LOOPBACK_VAR,
        media: public,
        plain_media: true,
    })?;
    run(url, options, cancel, &net)
}
fn run(url: &Url, options: &Options, cancel: &CancelToken, net: &dyn Api) -> Result<Output> {
    let site = site_host(url).ok_or(Error::InvalidUrl)?;
    let mut u = canonical(url).ok_or(Error::InvalidUrl)?;
    let scope: fn(&str) -> bool = match site {
        "hide.cx" => |h| h == "api.hide.cx",
        "hidrive.com" => |h| h == "my.hidrive.com",
        _ => |h| {
            ALL_DOMAINS.iter().any(|d| on_domain(h, d))
                || matches!(h, "api.slutdrive.com" | "play.openhub.tv")
        },
    };
    let mut w = Session::new(net, Some(cancel), scope);
    w.check()?;
    if options.max_items == 0 || options.max_pages == 0 {
        return Err(Error::Empty);
    }
    if !matches!(
        site,
        "m3u8" | "f4m" | "ram" | "nzb" | "kaltura.com" | "googlegroups.com"
    ) {
        u.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    }
    let mut out = List {
        source: &u,
        options,
        title: None,
        items: vec![],
        seen: HashSet::new(),
        referer: u.clone(),
    };
    let r = match site {
        "m3u8" | "f4m" | "nzb" | "ram" | "kaltura.com" | "hif.to" | "googlegroups.com" => {
            media::generic(site, net, cancel, &mut out)
        }
        "gronkh.tv" => media::gronkh(net, cancel, &mut w, &mut out),
        "hide.cx" => cloud::hide(&mut w, &mut out),
        "hidrive.com" => cloud::drive(&mut w, &mut out),
        "hightail.com" => cloud::tail(&mut w, &mut out),
        "gopro.com" => cloud::gopro(&mut w, &mut out),
        "girlsreleased.com" => cloud::released(&mut w, &mut out),
        _ => pages::crawl(site, &mut w, &mut out),
    };
    w.check()?;
    out.finish(r)
}
