use crate::{
    crawl::{
        Entry, Error, Options, Output, extract_href_urls, extract_plaintext_urls, parse_http_url,
        referer_headers,
    },
    hostweb::{
        Api, CookieJar, Net, Scope, read_text, redirect,
        text::{Pattern, decode, first, rx, size, url_name},
    },
    providers::on_domain,
};
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use serde_json::Value;
use std::collections::HashSet;
use url::Url;

mod links;
mod lists;
mod media;
use routes::family;
mod routes;
#[cfg(test)]
mod tests;
pub use routes::{ALL_DOMAINS, canonical, is_container, link_id, site_host};

pub const LOOPBACK_VAR: &str = "JD_DEC_PACK_12_BASE_URL";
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
fn required<'a>(re: &Pattern, s: &'a str) -> Result<&'a str> {
    first(re, s).ok_or(Error::Protocol)
}
fn values<'a>(re: &'a Pattern, s: &'a str) -> impl Iterator<Item = &'a str> {
    re.captures_iter(s)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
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
        family(h) == Some(self.site) || (self.site == "redbull.com" && player_host(h))
    }
    fn wait(&self, ticks: u32) -> Result<()> {
        for _ in 0..ticks {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            self.api.pause(std::time::Duration::from_millis(250));
        }
        Ok(())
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
                || !u.username().is_empty()
                || u.password().is_some()
            {
                return Err(Error::Unsupported);
            }
            let cookie = self.cookies.header_for(&u);
            let res = if let Some(data) = post.take() {
                self.api.post(&u, headers, data, cookie)
            } else {
                self.api.get(&u, headers, cookie)
            }
            .map_err(|_| Error::Network)?;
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
            let status = res.status().as_u16();
            self.status(status, res.headers())?;
            let length = res
                .headers()
                .get(header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok()?.parse::<u64>().ok());
            if self.site == "rpnet.biz"
                && status == 200
                && (res.headers().contains_key(header::CONTENT_DISPOSITION)
                    || (!u.path().ends_with("$/")
                        && length.is_some_and(|n| n > 0)
                        && !u.path().ends_with('/')))
            {
                self.push(
                    Entry::new(start.clone())
                        .with_size(length)
                        .with_name(url_name(leaf(start))),
                );
                return Ok(Page {
                    url: u,
                    body: String::new(),
                    location: None,
                });
            }
            let body = read_text(res)?;
            check_page(&u, &body)?;
            match status {
                403 | 451 => return Err(Error::Restricted),
                200..=299 => {
                    return Ok(Page {
                        url: u,
                        body,
                        location: None,
                    });
                }
                _ => return Err(Error::Protocol),
            }
        }
        Err(Error::Protocol)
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
            "reddxxx.com" => self.add(&u.as_str().replacen("reddxxx.com", "reddit.com", 1)),
            "rpnet.biz" => self.directory(u),
            "rapidgator.net" => self.rapid(u),
            "recu.me" | "recordbate.com" => self.profile(u),
            "rappers.in" => self.music(u),
            "redbull.com" => self.bull(u),
            "reverbnation.com" => self.songs(u),
            "propstoreauction.com" => self.auction(u),
            "publicfeet.com" => self.gallery(u),
            "putlockerhd.io" => self.embeds(u),
            "reactor.cc" => self.images(u),
            "rghost.net" => self.ghost(u),
            "protect-stream.com" => self.stream(u),
            "peeplink.in" => self.paste(u),
            "protected.to" => self.protected(u),
            _ => self.short(u),
        }
    }
}

pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output> {
    let u = canonical(url).ok_or(Error::InvalidUrl)?;
    let site = site_host(&u).and_then(family).ok_or(Error::InvalidUrl)?;
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    if options.max_pages == 0 || options.max_items == 0 {
        return Err(Error::Empty);
    }
    let api = Net::new(Scope {
        label: "dec_pack_12",
        loopback_var: LOOPBACK_VAR,
        media: |h| family(h).is_some() || player_host(h),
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

fn check_page(u: &Url, body: &str) -> Result<()> {
    if u.path() == "/404" {
        return Err(Error::NotFound);
    }
    let captcha = rx!(
        r#"class=["'](?:g-recaptcha|cf-turnstile|QapTcha)|captcha_required|id=["']checkCaptcha|CaptchaInputText"#
    );
    if captcha.is_match(body) {
        return Err(Error::CaptchaRequired);
    }
    if u.path().starts_with("/login") || body.contains("login_required") {
        return Err(Error::AccountRequired);
    }
    if rx!(r#"password_required|name=["'](?:folder_)?password["']"#).is_match(body) {
        return Err(Error::PasswordRequired);
    }
    Ok(())
}

impl Crawler<'_> {
    fn status(&self, status: u16, headers: &HeaderMap) -> Result<()> {
        match status {
            404 | 410 => return Err(Error::NotFound),
            409 if self.site == "rghost.net" => return Err(Error::NotFound),
            403 if self.site == "peeplink.in" => return Err(Error::NotFound),
            401 => return Err(Error::AccountRequired),
            429 | 503 => {
                let delay = headers
                    .get(header::RETRY_AFTER)
                    .and_then(|v| v.to_str().ok()?.trim().parse().ok());
                return Err(Error::RateLimited(
                    delay.map(std::time::Duration::from_secs),
                ));
            }
            _ => {}
        }
        Ok(())
    }
}

fn player_host(h: &str) -> bool {
    on_domain(h, "redbull.tv") || on_domain(h, "rbmbtnx.net")
}
