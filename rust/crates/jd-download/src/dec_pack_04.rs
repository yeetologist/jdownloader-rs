mod api;
mod html;
mod pages;
mod routes;
#[cfg(test)]
mod tests;

use crate::{
    crawl::{Entry, Error, Options, Output, parse_http_url},
    hostweb::{
        Api, Method, Net, Page, Scope, Session, read_text, redirect,
        text::{Pattern, decode, first, rx, size},
    },
    providers::on_domain,
};
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use reqwest::Url;
pub use routes::{ALL_DOMAINS, canonical, is_container, link_id, site_host};
use serde_json::Value;
use std::collections::HashSet;
pub const LOOPBACK_VAR: &str = "JD_DEC_PACK_04_ALLOW_LOOPBACK";

pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output, Error> {
    let net = Net::new(Scope {
        label: "D-F crawler",
        loopback_var: LOOPBACK_VAR,
        media: routes::allowed,
        plain_media: false,
    })?;
    run(&net, url, options, cancel)
}

struct Pack<'a> {
    web: Session<'a, dyn Api + 'a>,
    root: Url,
    host: &'static str,
    options: &'a Options,
    package: Option<String>,
    items: Vec<Entry>,
    seen: HashSet<Url>,
}

fn run(api: &dyn Api, url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output, Error> {
    let host = site_host(url).ok_or(Error::InvalidUrl)?;
    let root = canonical(url).ok_or(Error::InvalidUrl)?;
    let allowed: fn(&str) -> bool = if host == "fex.net" {
        |h| h == "api.fex.net"
    } else {
        routes::allowed
    };
    let mut pack = Pack {
        web: Session::new(api, Some(cancel), allowed),
        root,
        host,
        options,
        package: None,
        items: vec![],
        seen: HashSet::new(),
    };
    pack.web.check()?;
    if options.max_items == 0 || options.max_pages == 0 {
        return Err(Error::Empty);
    }
    let result = pack.collect();
    pack.web.check()?;
    if pack.items.is_empty() {
        result?;
        return Err(Error::Empty);
    }
    Ok(Output::finish(pack.package, pack.items, options.max_items).with_partial(result.err()))
}

fn join(base: &Url, s: &str) -> Result<Url, Error> {
    parse_http_url(s, Some(base)).ok_or(Error::Protocol)
}
fn values<'a>(re: &'a Pattern, s: &'a str) -> impl Iterator<Item = &'a str> {
    re.captures_iter(s)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
}
fn title(s: &str) -> Option<String> {
    first(rx!(r"<title>\s*([^<]+)</title>"), s).map(|v| decode(v.trim()))
}
fn og(s: &str) -> Option<String> {
    first(
        rx!(r#"property=["']og:title["']\s+content=["']([^"']+)"#),
        s,
    )
    .or_else(|| {
        first(
            rx!(r#"content=["']([^"']+)["']\s+property=["']og:title"#),
            s,
        )
    })
    .map(decode)
}
fn leaf(u: &Url) -> &str {
    u.path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
}
fn check(page: Page) -> Result<Page, Error> {
    let challenge = rx!(
        r"interstitial\.captcha-delivery\.com|cf-turnstile|g-recaptcha|h-captcha-response|The CAPTCHA was incorrect"
    );
    match page.status {
        404 | 410 | 400 => Err(Error::NotFound),
        _ if challenge.is_match(&page.body) => Err(Error::CaptchaRequired),
        401 => Err(Error::AccountRequired),
        403 => Err(Error::Restricted),
        429 => Err(Error::RateLimited(None)),
        200..=299 => Ok(page),
        _ => Err(Error::Protocol),
    }
}

impl Pack<'_> {
    fn full(&self) -> bool {
        self.items.len() >= self.options.max_items
    }
    fn add(&mut self, entry: Entry) {
        if !self.full() && self.seen.insert(entry.url.clone()) {
            self.items.push(entry.with_package(self.package.clone()));
        }
    }
    fn links(&mut self, base: &Url, html: &str, re: &Pattern) {
        for raw in values(re, html) {
            if self.full() {
                break;
            }
            if let Some(u) = parse_http_url(raw, Some(base)) {
                self.add(Entry::new(u));
            }
        }
    }
    fn get(&mut self, url: &Url) -> Result<Page, Error> {
        check(self.web.page(Method::Get, url)?)
    }
    fn collect(&mut self) -> Result<(), Error> {
        let u = self.root.clone();
        match self.host {
            "fex.net" => return self.fex(),
            "discuss.eroscripts.com" => return self.topic(),
            "fantasymassage.com" => return Err(Error::AccountRequired),
            "erotelki.org" if u.path() == "/engine/go.php" => return self.erotelki(&u, ""),
            "efukt.com" if u.path() == "/view.gif.php" => {
                self.add(Entry::new(u));
                return Ok(());
            }
            "efukt.com" | "fc.lc" | "d-ld.net" => return self.short(u),
            _ => {}
        }
        let p = self.get(&u)?;
        let s = p.body.as_str();
        match self.host {
            "dw.com" => self.dw(&p.url, s),
            "ebiblioteca.org" => self.books(&p.url, s),
            "8muses.com" => self.muses(&p),
            "embedy.cc" => self.embedy(&p.url, s),
            "emulatorgames.net" => self.games(&p.url, s),
            "festivalohnebands.de" => self.festival(&p.url, s),
            "fembed.com" | "watch-jav-english.live" => self.fembed(&p.url, s),
            "8tracks.com" => self.tracks(&p.url, s),
            "erotelki.org" => self.erotelki(&p.url, s),
            _ => self.html(&p.url, s),
        }
    }
}
