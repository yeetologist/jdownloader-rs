use crate::{
    crawl::{
        Entry, Error, Options, Output, extract_href_urls, extract_plaintext_urls, parse_http_url,
        referer_headers,
    },
    hostweb::{
        Api, CookieJar, Net, Scope, read_text, redirect,
        text::{Pattern, decode, first, rx, url_name},
    },
    providers::on_domain,
};
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use serde_json::Value;
use std::collections::HashSet;
use url::Url;

use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE_NO_PAD},
};
use domains::{DJ, PEER, PORTAL, TV};
mod api;
mod dj;
mod domains;
mod galleries;
mod links;
mod media;
pub use domains::ALL_DOMAINS;
mod routes;
#[cfg(test)]
mod tests;
pub use routes::{canonical, is_container, link_id, site_host};

pub const LOOPBACK_VAR: &str = "JD_DEC_PACK_11_BASE_URL";
type Result<T> = std::result::Result<T, Error>;

fn url(raw: &str) -> Result<Url> {
    parse_http_url(raw, None).ok_or(Error::Protocol)
}
fn join(base: &Url, raw: &str) -> Result<Url> {
    parse_http_url(raw, Some(base)).ok_or(Error::Protocol)
}
fn leaf(u: &Url) -> &str {
    u.path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
}
fn json(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| Error::Protocol)
}
fn field(v: &Value) -> Result<&str> {
    v.as_str().filter(|s| !s.is_empty()).ok_or(Error::Protocol)
}
fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}
fn rows(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
fn required<'a>(re: &Pattern, s: &'a str) -> Result<&'a str> {
    first(re, s).ok_or(Error::Protocol)
}
fn values<'a>(re: &'a Pattern, s: &'a str) -> impl Iterator<Item = &'a str> {
    re.captures_iter(s)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
}
fn title(s: &str) -> Option<String> {
    first(rx!(r"<title>\s*([^<]+?)\s*</title>"), s).map(decode)
}
fn unbase(raw: &str) -> Result<String> {
    let clean = raw.trim_end_matches('=');
    let bytes = STANDARD
        .decode(raw)
        .or_else(|_| STANDARD_NO_PAD.decode(clean))
        .or_else(|_| URL_SAFE_NO_PAD.decode(clean))
        .map_err(|_| Error::Protocol)?;
    String::from_utf8(bytes).map_err(|_| Error::Protocol)
}
fn ajax(u: &Url) -> HeaderMap {
    let mut headers = referer_headers(u);
    headers.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    headers
}

struct Page {
    url: Url,
    body: String,
    location: Option<Url>,
}
struct Crawler<'a> {
    site: &'static str,
    options: &'a Options,
    api: &'a dyn Api,
    cancel: &'a CancelToken,
    cookies: CookieJar,
    items: Vec<Entry>,
    seen: HashSet<Url>,
    title: Option<String>,
}

impl Crawler<'_> {
    fn full(&self) -> bool {
        self.items.len() >= self.options.max_items
    }
    fn push(&mut self, e: Entry) {
        if !self.full() && self.seen.insert(e.url.clone()) {
            self.items.push(e);
        }
    }
    fn add(&mut self, raw: &str) -> Result<()> {
        self.push(Entry::new(url(raw)?));
        Ok(())
    }
    fn allowed(&self, h: &str) -> bool {
        if PEER.binary_search(&self.site).is_ok() {
            return h == self.site || h.strip_prefix("www.") == Some(self.site);
        }
        on_domain(h, self.site)
    }
    fn request(
        &mut self,
        start: &Url,
        headers: &HeaderMap,
        mut post: Option<String>,
        follow: bool,
    ) -> Result<Page> {
        let mut u = start.clone();
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            if !u.host_str().is_some_and(|h| self.allowed(h))
                || u.port().is_some()
                || u.scheme() != "https"
            {
                return Err(Error::Unsupported);
            }
            let cookie = self.cookies.header_for(&u);
            let res = if let Some(data) = post.take() {
                self.api.post(&u, headers, data, cookie)
            } else {
                self.api.get(&u, headers, cookie)
            }
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::InvalidInput {
                    Error::Unsupported
                } else {
                    Error::Network
                }
            })?;
            self.cookies.absorb(&u, res.headers());
            if let Some(target) = redirect(res.status(), res.headers(), &u) {
                let next = target?;
                if !matches!(next.scheme(), "http" | "https")
                    || !next.username().is_empty()
                    || next.password().is_some()
                {
                    return Err(Error::Protocol);
                }
                if follow && next.host_str().is_some_and(|h| self.allowed(h)) {
                    u = next;
                    continue;
                }
                return Ok(Page {
                    url: u,
                    location: Some(next),
                    body: String::new(),
                });
            }
            return self.response(u, res);
        }
        Err(Error::Protocol)
    }
    fn response(&self, u: Url, res: crate::probe::Response) -> Result<Page> {
        let status = res.status().as_u16();
        match status {
            404 | 410 => return Err(Error::NotFound),
            401 => return Err(Error::AccountRequired),
            402 if self.site != "playeur.com" => return Err(Error::AccountRequired),
            429 | 503 => {
                let delay = res
                    .headers()
                    .get(header::RETRY_AFTER)
                    .and_then(|v| v.to_str().ok()?.trim().parse().ok());
                return Err(Error::RateLimited(
                    delay.map(std::time::Duration::from_secs),
                ));
            }
            200 if self.site == "otaku-attitude.net"
                && (res.headers().contains_key(header::CONTENT_DISPOSITION)
                    || res
                        .headers()
                        .get(header::CONTENT_TYPE)
                        .and_then(|v| v.to_str().ok())
                        .is_some_and(|t| {
                            t.starts_with("video/") || t.starts_with("application/octet-stream")
                        })) =>
            {
                return Ok(Page {
                    url: u.clone(),
                    location: Some(u),
                    body: String::new(),
                });
            }
            _ => {}
        }
        let body = read_text(res)?;
        if u.path().starts_with("/login")
            || body.contains("login_required")
            || body.contains("To access the exclusive category you need to purchase")
        {
            return Err(Error::AccountRequired);
        }
        if rx!(r#"password_required|name=["']password["']"#).is_match(&body) {
            return Err(Error::PasswordRequired);
        }
        if rx!(r#"class=["'](?:recaptcha-form|g-recaptcha|cf-turnstile)|captcha_required"#)
            .is_match(&body)
        {
            return Err(Error::CaptchaRequired);
        }
        match status {
            403 | 451 => Err(Error::Restricted),
            200..=299 | 402 => Ok(Page {
                url: u,
                body,
                location: None,
            }),
            _ => Err(Error::Protocol),
        }
    }
    fn get(&mut self, u: &Url) -> Result<Page> {
        let p = self.request(u, &HeaderMap::new(), None, true)?;
        if p.location.is_some() {
            return Err(Error::Unsupported);
        }
        Ok(p)
    }
    fn dispatch(&mut self, u: &Url) -> Result<()> {
        match self.site {
            "playeur.com" => self.playeur(u),
            "pony.fm" => self.pony(u),
            "pietsmiet.de" => self.piet(u),
            "pluralsight.com" => self.course(u),
            "otaku-attitude.net" => self.otaku(u),
            "porn.com" => self.porn(u),
            "porn4k.to" => {
                self.cookies.set_domain(self.site, "hasVsitedSite", "yes");
                let p = self.get(u)?;
                self.blog(&p)
            }
            "otrkeyfinder.com" | "parisanime.com" | "prnt.sc" | "prialepaste.com"
            | "anonymizer.link" | "pornroleplay.org" => self.link(u),
            s if s.starts_with("primewire.") => self.link(u),
            s if PEER.binary_search(&s).is_ok() => self.peer(u),
            s if PORTAL.contains(&s) => {
                Err(if u.host_str().is_some_and(|h| h.starts_with("site-ma.")) {
                    Error::AccountRequired
                } else {
                    Error::Unsupported
                })
            }
            s if DJ.contains(&s) => self.dj(u),
            s if TV.contains(&s) => self.tv(u),
            _ => {
                let p = self.get(u)?;
                self.gallery(&p)
            }
        }
    }
}

pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output> {
    let u = canonical(url).ok_or(Error::InvalidUrl)?;
    let site = site_host(&u).ok_or(Error::InvalidUrl)?;
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    if options.max_pages == 0 || options.max_items == 0 {
        return Err(Error::Empty);
    }
    let api = Net::new(Scope {
        label: "dec_pack_11",
        loopback_var: LOOPBACK_VAR,
        media: |h| {
            routes::domain(h).is_some()
                || domains::SITES
                    .iter()
                    .chain(DJ)
                    .chain(TV)
                    .any(|d| on_domain(h, d))
                || h.strip_prefix("www.")
                    .is_some_and(|n| PEER.binary_search(&n).is_ok())
        },
        plain_media: false,
    })?;
    let mut c = Crawler {
        site,
        api: &api,
        options,
        cancel,
        cookies: CookieJar::default(),
        items: Vec::new(),
        seen: HashSet::new(),
        title: None,
    };
    let result = c.dispatch(&u);
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    if c.items.is_empty() {
        result?;
        return Err(Error::Empty);
    }
    let items = c
        .items
        .into_iter()
        .map(|e| {
            if e.package.is_none() {
                e.with_package(c.title.clone()).with_subdir(c.title.clone())
            } else {
                e
            }
        })
        .collect();
    Ok(Output::finish(c.title, items, options.max_items).with_partial(result.err()))
}
