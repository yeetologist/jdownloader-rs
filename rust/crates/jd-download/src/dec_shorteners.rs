mod domains;
mod forms;
mod routes;
mod standalone;
#[cfg(test)]
mod tests;
use crate::{
    crawl::{Entry, Error, Options, Output, parse_http_url, referer_headers},
    hostweb::{
        Api, CookieJar, Net, Scope, read_text, redirect,
        text::{first, rx},
    },
    providers::on_domain,
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
pub use domains::ALL_DOMAINS;
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use routes::{domain, route};
use serde_json::Value;
use std::time::Duration;

pub const LOOPBACK_VAR: &str = "JD_DEC_SHORTENERS_ALLOW_LOOPBACK";

fn valid(u: &Url) -> bool {
    matches!(u.scheme(), "http" | "https")
        && u.has_host()
        && u.username().is_empty()
        && u.password().is_none()
        && u.port().is_none()
}
#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    Some(route(url)?.0)
}
#[must_use]
pub fn is_container(url: &Url) -> bool {
    route(url).is_some()
}
#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    routes::normalize(url)
}
#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    let u = canonical(url)?;
    Some(format!(
        "{}://{}",
        u.host_str()?,
        u[url::Position::BeforePath..].trim_start_matches('/')
    ))
}
pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output, Error> {
    let net = Net::new(Scope {
        label: "shortener",
        loopback_var: LOOPBACK_VAR,
        media: |h| {
            domain(h).is_some() || matches!(h, "sama-pro.com" | "themezon.net" | "cllkme.com")
        },
        plain_media: true,
    })?;
    run(url, options, cancel, &net)
}

fn run(url: &Url, options: &Options, cancel: &CancelToken, api: &dyn Api) -> Result<Output, Error> {
    let (_, family) = route(url).ok_or(Error::InvalidUrl)?;
    let start = canonical(url).ok_or(Error::InvalidUrl)?;
    let mut ctx = Context {
        family,
        api,
        cancel,
        jar: CookieJar::default(),
        options,
        steps: 0,
    };
    ctx.check()?;
    if options.max_items == 0 || options.max_pages == 0 {
        return Err(Error::Empty);
    }
    let target = if let Some(result) = standalone::embedded(&start, family) {
        result?
    } else {
        forms::validate(&start, family)?;
        ctx.resolve(&start)?
    };
    ctx.check()?;
    if !valid(&target) {
        return Err(Error::Unsupported);
    }
    if target == start || canonical(&target).as_ref() == Some(&start) {
        return Err(Error::Empty);
    }
    if target.host_str() == Some("deleted") {
        return Err(Error::NotFound);
    }
    let mut item = Entry::new(target);
    if family == "bc.vc" && start.path().starts_with("//") {
        item.referer = Some(start);
    }
    Ok(Output::finish(None, vec![item], options.max_items))
}

fn b64(s: &str) -> Option<String> {
    let s = s.replace(['-', ' '], "+").replace('_', "/");
    let bytes = STANDARD
        .decode(&s)
        .or_else(|_| STANDARD_NO_PAD.decode(&s))
        .ok()?;
    String::from_utf8(bytes).ok()
}
fn query(u: &Url, key: &str) -> Option<String> {
    u.query_pairs()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
}
fn target(raw: &str, base: Option<&Url>) -> Result<Url, Error> {
    parse_http_url(&raw.replace(r"\/", "/"), base)
        .filter(valid)
        .ok_or(Error::Unsupported)
}

struct Request {
    url: Url,
    referer: Option<Url>,
    body: Option<String>,
    ajax: bool,
    csrf: Option<String>,
}
impl Request {
    fn get(url: Url) -> Self {
        Self {
            url,
            referer: None,
            body: None,
            ajax: false,
            csrf: None,
        }
    }
    fn post(url: Url, data: &[(&str, &str)], ajax: bool) -> Self {
        Self {
            body: Some(
                url::form_urlencoded::Serializer::new(String::new())
                    .extend_pairs(data.iter().copied())
                    .finish(),
            ),
            ajax,
            ..Self::get(url)
        }
    }
    fn headers(&self) -> Result<HeaderMap, Error> {
        let mut h = self
            .referer
            .as_ref()
            .map_or_else(HeaderMap::new, referer_headers);
        if self.body.is_some() {
            h.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/x-www-form-urlencoded; charset=UTF-8"),
            );
            let origin = self
                .referer
                .as_ref()
                .map_or(&self.url, |u| u)
                .origin()
                .ascii_serialization();
            h.insert(
                header::ORIGIN,
                HeaderValue::from_str(&origin).map_err(|_| Error::InvalidUrl)?,
            );
        }
        if self.ajax {
            h.insert(
                "x-requested-with",
                HeaderValue::from_static("XMLHttpRequest"),
            );
            h.insert(
                header::ACCEPT,
                HeaderValue::from_static("application/json, text/javascript, */*; q=0.01"),
            );
        }
        if let Some(token) = &self.csrf {
            h.insert(
                "x-csrf-token",
                HeaderValue::from_str(token).map_err(|_| Error::Unsupported)?,
            );
        }
        Ok(h)
    }
}
enum Step {
    Done(Url),
    Next(Request),
}
struct Context<'a> {
    api: &'a dyn Api,
    family: &'static str,
    cancel: &'a CancelToken,
    jar: CookieJar,
    options: &'a Options,
    steps: usize,
}
impl Context<'_> {
    fn check(&self) -> Result<(), Error> {
        if self.cancel.is_cancelled() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
    fn wait(&self, ms: u64) -> Result<(), Error> {
        if ms > 120_000 {
            return Err(Error::RateLimited(Some(Duration::from_millis(ms))));
        }
        let mut left = ms;
        while left > 0 {
            self.check()?;
            let chunk = left.min(100);
            self.api.pause(Duration::from_millis(chunk));
            left -= chunk;
        }
        self.check()
    }
    fn resolve(&mut self, start: &Url) -> Result<Url, Error> {
        let mut req = Request::get(start.clone());
        req.referer = forms::referer(self.family);
        if self.family == "arabplus2.co" {
            self.jar.set_domain(self.family, "iwashere", "yes");
        }
        if start.host_str() == Some("clkme.in") {
            req.url
                .set_host(Some("cllkme.com"))
                .map_err(|_| Error::InvalidUrl)?;
        }
        let mut redirects = 0;
        for _ in 0..self.options.max_pages.min(48) {
            self.check()?;
            let u = &req.url;
            if !valid(u) {
                return Err(Error::Unsupported);
            }
            let h = req.headers()?;
            let cookie = self.jar.header_for(u);
            let response = match req.body.take() {
                Some(data) => self.api.post(u, &h, data, cookie),
                None => self.api.get(u, &h, cookie),
            }
            .map_err(|_| Error::Network)?;
            self.check()?;
            let status = response.status();
            let headers = response.headers();
            self.jar.absorb(u, headers);
            if status.as_u16() == 429 {
                let delay = headers
                    .get(header::RETRY_AFTER)
                    .and_then(|v| v.to_str().ok()?.parse().ok())
                    .map(Duration::from_secs);
                return Err(Error::RateLimited(delay));
            }
            if matches!(status.as_u16(), 404 | 410) {
                return Err(Error::NotFound);
            }
            let location = redirect(status, headers, u).transpose()?;
            let refresh = headers
                .get("refresh")
                .and_then(|v| v.to_str().ok())
                .and_then(forms::refresh)
                .map(str::to_owned);
            let step = if let Some(dest) = location {
                redirects += 1;
                if redirects > 10 || (self.family == "bc.vc" && redirects > 5) {
                    return Err(Error::NotFound);
                }
                self.follow(start, u, dest)?
            } else {
                let html = forms::expand(read_text(response)?);
                forms::check_page(&html, self.family)?;
                match status.as_u16() {
                    403 => return Err(Error::NotFound),
                    500..=599 => return Err(Error::Network),
                    _ if !status.is_success() => return Err(Error::Unsupported),
                    _ => {}
                }
                self.steps += 1;
                if let Some(raw) = refresh {
                    self.follow(start, u, target(&raw, Some(u))?)?
                } else {
                    if html.trim().is_empty() {
                        return Err(Error::Empty);
                    }
                    self.page(start, u, &html)?
                }
            };
            match step {
                Step::Done(dest) => return Ok(dest),
                Step::Next(mut next) => {
                    if next.referer.is_none() && next.url.origin() == u.origin() {
                        next.referer = Some(u.clone());
                    }
                    req = next;
                }
            }
        }
        Err(Error::Unsupported)
    }

    fn follow(&self, start: &Url, u: &Url, dest: Url) -> Result<Step, Error> {
        if !valid(&dest) {
            return Err(Error::Unsupported);
        }
        if matches!(self.family, "tinyurl.com" | "goo.gl" | "share.google") {
            return Ok(Step::Done(dest));
        }
        if let Some(next) = forms::landing(start, &dest, self.family)? {
            return Ok(Step::Next(next));
        }
        let same = dest.host_str() == u.host_str()
            || dest.host_str().and_then(domain).and_then(domains::family) == Some(self.family);
        if !same {
            return Ok(Step::Done(dest));
        }
        if self.family == "swzz.xyz"
            && dest.path().starts_with("/t/")
            && start.path().matches('/').count() == 1
        {
            return Err(Error::NotFound);
        }
        if dest == *u
            || dest.path() == "/"
            || dest.path() == "/login"
            || dest.path() == "/HTTP404.html"
            || dest.path().contains("link-deleted.php")
            || dest.path().starts_with("/suspended")
            || (self.family == "gourl.us" && query(&dest, "e").is_some())
        {
            return Err(Error::NotFound);
        }
        if u.scheme() == "https" && dest.scheme() == "http" {
            return Err(Error::Unsupported);
        }
        Ok(Step::Next(Request::get(dest)))
    }
}
