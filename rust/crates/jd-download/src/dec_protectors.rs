use crate::{
    crawl::{
        Entry, Error, Options, Output, extract_plaintext_urls, parse_http_url, referer_headers,
    },
    hostweb::{
        Api, CookieJar, Net, Scope, read_text, redirect,
        text::{decode, first, rx, size},
    },
    providers::on_domain,
};
use base64::engine::general_purpose::STANDARD;
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use serde_json::Value;
use std::collections::HashSet;
use url::Url;

mod aes {
    include!("dec_cloud_folders/aes.rs");
}
mod containers;
mod pages;
mod routes;
#[cfg(test)]
mod tests;
use routes::family;
pub use routes::{ALL_DOMAINS, canonical, is_container, link_id, site_host};

pub const LOOPBACK_VAR: &str = "JD_DEC_PROTECTORS_ALLOW_LOOPBACK";
type Result<T> = std::result::Result<T, Error>;

pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output> {
    let net = Net::new(Scope {
        label: "protector",
        loopback_var: LOOPBACK_VAR,
        media: |h| family(h).is_some(),
        plain_media: false,
    })?;
    run(url, options, cancel, &net)
}

fn run(url: &Url, options: &Options, cancel: &CancelToken, api: &dyn Api) -> Result<Output> {
    let site = site_host(url).ok_or(Error::InvalidUrl)?;
    let start = canonical(url).ok_or(Error::InvalidUrl)?;
    let mut state = State {
        site,
        origin: start.origin(),
        unlocked: false,
        api,
        options,
        cancel,
        cookies: CookieJar::default(),
        pages: 0,
        seen: HashSet::new(),
        items: Vec::new(),
        title: None,
    };
    state.check()?;
    let result = match site {
        "f95zone.to" => Err(Error::AccountRequired),
        "lbx.to" => {
            state.add(start);
            Ok(())
        }
        "linkbox.to" => containers::linkbox(&mut state, start),
        _ => pages::visit(&mut state, start),
    };
    state.check()?;
    if state.items.is_empty() {
        result?;
        return Err(Error::Empty);
    }
    Ok(Output::finish(state.title, state.items, options.max_items).with_partial(result.err()))
}

struct State<'a> {
    site: &'static str,
    origin: url::Origin,
    unlocked: bool,
    api: &'a dyn Api,
    options: &'a Options,
    cancel: &'a CancelToken,
    cookies: CookieJar,
    pages: usize,
    seen: HashSet<Url>,
    items: Vec<Entry>,
    title: Option<String>,
}
enum Payload {
    Form(String),
    Json(Value),
}
struct Page {
    url: Url,
    body: String,
}

fn param(url: &Url, key: &str) -> Option<String> {
    url.query_pairs()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
}
fn join(url: &Url, raw: &str) -> Result<Url> {
    parse_http_url(raw, Some(url)).ok_or(Error::Protocol)
}
fn json(body: &str) -> Result<Value> {
    serde_json::from_str(body).map_err(|_| Error::Protocol)
}

impl State<'_> {
    fn check(&self) -> Result<()> {
        if self.cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        Ok(())
    }
    fn full(&self) -> bool {
        self.items.len() >= self.options.max_items
    }
    fn push(&mut self, item: Entry) {
        if !self.full() && self.seen.insert(item.url.clone()) {
            let mut item = item.with_package(self.title.clone());
            if self.unlocked && matches!(self.site, "linkhub.icu" | "linkguard.org") {
                item = item.with_password(self.options.password.clone());
            }
            self.items.push(item);
        }
    }
    fn add(&mut self, url: Url) {
        self.push(Entry::new(url));
    }
    fn internal(&self, url: &Url) -> bool {
        url.host_str().and_then(family) == Some(self.site)
    }
    fn password(&self, url: &Url) -> Result<&str> {
        if url.origin() != self.origin {
            return Err(Error::Restricted);
        }
        self.options
            .password
            .as_deref()
            .filter(|p| !p.is_empty())
            .ok_or(Error::PasswordRequired)
    }
    fn request(
        &mut self,
        url: &Url,
        from: Option<&Url>,
        post: Option<&Payload>,
    ) -> Result<crate::probe::Response> {
        self.check()?;
        if self.pages >= self.options.max_pages || self.full() {
            return Err(Error::Unsupported);
        }
        if !self.internal(url)
            || url.scheme() != "https"
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(Error::Restricted);
        }
        self.pages += 1;
        let mut headers = from
            .filter(|u| u.origin() == url.origin())
            .map_or_else(HeaderMap::new, referer_headers);
        let cookie = self.cookies.header_for(url);
        let response = if let Some(data) = post {
            let (mime, body) = match data {
                Payload::Form(s) => ("application/x-www-form-urlencoded", s.clone()),
                Payload::Json(v) => {
                    headers.insert(
                        header::ORIGIN,
                        HeaderValue::from_str(&url.origin().ascii_serialization())
                            .map_err(|_| Error::Protocol)?,
                    );
                    ("application/json;charset=UTF-8", v.to_string())
                }
            };
            headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
            self.api.post(url, &headers, body, cookie)
        } else {
            self.api.get(url, &headers, cookie)
        }
        .map_err(|_| Error::Network)?;
        self.cookies.absorb(url, response.headers());
        if let Some(seconds) = crate::retry::response_delay(&response) {
            return Err(Error::RateLimited(Some(std::time::Duration::from_secs(
                seconds,
            ))));
        }
        if response.status().as_u16() == 429 {
            return Err(Error::RateLimited(None));
        }
        Ok(response)
    }
    fn fetch(
        &mut self,
        mut url: Url,
        mut from: Option<Url>,
        mut post: Option<Payload>,
    ) -> Result<Option<Page>> {
        for _ in 0..10 {
            let response = self.request(&url, from.as_ref(), post.as_ref())?;
            let code = response.status().as_u16();
            if let Some(next) = redirect(response.status(), response.headers(), &url) {
                let next = next?;
                let next = parse_http_url(next.as_str(), None).ok_or(Error::Protocol)?;
                if !self.internal(&next) {
                    if self.site == "downl.ink" {
                        return Err(Error::RateLimited(None));
                    }
                    if post.is_some() && matches!(code, 307 | 308) {
                        return Err(Error::Restricted);
                    }
                    self.add(next);
                    return Ok(None);
                }
                if self.site == "protect-mylinks.com" && url.path().starts_with("/v") {
                    return Err(Error::CaptchaRequired);
                }
                if !matches!(code, 307 | 308) {
                    post = None;
                }
                if post.is_some() && url.origin() != next.origin() {
                    return Err(Error::Restricted);
                }
                from = Some(url);
                url = next;
                continue;
            }
            let body = read_text(response)?;
            pages::check(self.site, &url, code, &body)?;
            return Ok(Some(Page { url, body }));
        }
        Err(Error::Protocol)
    }
}
