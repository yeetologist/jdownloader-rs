use crate::{
    crawl::{
        Entry, Error, Options, Output, extract_href_urls, extract_plaintext_urls, parse_http_url,
        referer_headers,
    },
    hostweb::{
        Api, CookieJar, Net, Scope, read_text, redirect,
        text::{Pattern, decode, first, rx, size},
    },
    providers::on_domain,
};
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use serde_json::Value;
use std::collections::HashSet;
use url::Url;

mod cursor;
mod lists;
mod media;
mod pages;
mod shows;
use routes::family;
mod routes;
#[cfg(test)]
mod tests;
pub use routes::{ALL_DOMAINS, canonical, is_container, link_id, site_host};

pub const LOOPBACK_VAR: &str = "JD_DEC_PACK_16_BASE_URL";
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
        family(h) == Some(self.site) || (self.site == "mtv.de" && player_host(h))
    }
    fn request(
        &mut self,
        start: &Url,
        headers: &HeaderMap,
        mut post: Option<String>,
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
            let res = if headers.contains_key(header::AUTHORIZATION) {
                cursor::get(&u, headers, cookie)
            } else if let Some(data) = post.take() {
                self.api.post(&u, headers, data, cookie)
            } else {
                self.api.get(&u, headers, cookie)
            }
            .map_err(|_| Error::Network)?;
            self.cookies.absorb(&u, res.headers());
            if let Some(target) = redirect(res.status(), res.headers(), &u) {
                let next = target?;
                if next.origin() != u.origin() && headers.contains_key(header::AUTHORIZATION) {
                    return Err(Error::Unsupported);
                }
                u = next;
                continue;
            }
            let status = res.status().as_u16();
            let body = read_text(res)?;
            if rx!(r#"turnstile-form|class=["'](?:g-recaptcha|cf-turnstile)|captcha_required"#)
                .is_match(&body)
            {
                return Err(Error::CaptchaRequired);
            }
            match status {
                404 | 410 => return Err(Error::NotFound),
                500 if self.site == "videofloppy.com" => return Err(Error::NotFound),
                403 if self.site == "video.fc2.com" => return Err(Error::AccountRequired),
                401 => return Err(Error::AccountRequired),
                429 | 503 => return Err(Error::RateLimited(None)),
                _ if u.path().starts_with("/login") || body.contains("login_required") => {
                    return Err(Error::AccountRequired);
                }
                _ if body.contains("password_required")
                    || rx!(r#"name=["'](?:folder_)?password["']"#).is_match(&body) =>
                {
                    return Err(Error::PasswordRequired);
                }
                403 | 451 => return Err(Error::Restricted),
                200..=299 => return Ok(Page { url: u, body }),
                _ => return Err(Error::Protocol),
            }
        }
        Err(Error::Protocol)
    }
    fn get(&mut self, u: &Url) -> Result<Page> {
        self.request(u, &HeaderMap::new(), None)
    }
    fn ajax(&mut self, base: &Url, path: &str, data: Option<String>) -> Result<String> {
        let mut headers = referer_headers(base);
        headers.insert(
            "X-Requested-With",
            HeaderValue::from_static("XMLHttpRequest"),
        );
        if data.is_some() {
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/x-www-form-urlencoded"),
            );
        }
        Ok(self.request(&join(base, path)?, &headers, data)?.body)
    }
    fn dispatch(&mut self, u: &Url) -> Result<()> {
        match self.site {
            "vdisk.cn" => self.disk(u),
            "titfap.com" => self.mirrors(u),
            "pornxs.com" => self.playlist(u),
            "vidbasic.top" => self.basic(u),
            "streameeeeee.site" => self.cloud(u),
            "videobox.com" => Err(Error::AccountRequired),
            "video.fc2.com" => self.fc2(u),
            "vidsrc.sh" => self.vidsrc(u),
            "viet69.be" => self.viet(u),
            "vine.co" => self.vine(u),
            "vipergirls.to" if u.path().starts_with("/threads/") => self.board(u),
            "vsco.co" => self.vsco(u),
            "vvvvid.it" => self.show(u),
            "wcostream.com" => self.stream(u),
            "mtv.de" => self.viva(u),
            _ => self.page(u),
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
        label: "dec_pack_16",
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

fn player_host(h: &str) -> bool {
    on_domain(h, "mtvnservices.com") || on_domain(h, "mtvn.com")
}
fn list(v: &Value) -> Result<&[Value]> {
    v.as_array().map(Vec::as_slice).ok_or(Error::Protocol)
}
fn number(v: &Value) -> Result<u64> {
    v.as_u64()
        .or_else(|| v.as_str()?.parse().ok())
        .ok_or(Error::Protocol)
}
fn query(u: &Url, k: &str) -> Option<String> {
    u.query_pairs()
        .find(|(key, _)| key == k)
        .map(|(_, value)| value.into_owned())
}
fn b64(s: &str) -> Result<String> {
    use base64::{
        Engine,
        engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
    };
    let bytes = STANDARD
        .decode(s)
        .or_else(|_| STANDARD_NO_PAD.decode(s))
        .map_err(|_| Error::Protocol)?;
    String::from_utf8(bytes).map_err(|_| Error::Protocol)
}
fn title(s: &str) -> Option<String> {
    first(
        rx!(r#"<meta[^>]+(?:property|name)=["']og:title["'][^>]+content=["']([^"']+)"#),
        s,
    )
    .map(|t| decode(t.trim()))
}
