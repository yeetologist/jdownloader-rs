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

mod albums;
mod links;
mod media;
mod routes;
#[cfg(test)]
mod tests;
pub use routes::{ALL_DOMAINS, canonical, is_container, link_id, site_host};

pub const LOOPBACK_VAR: &str = "JD_DEC_PACK_13_BASE_URL";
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
fn now() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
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
        on_domain(h, self.site)
            || match self.site {
                "video.rutube.ru" => h == "rutube.ru",
                "romhustler.net" | "romhustler.org" => {
                    on_domain(h, "romhustler.net") || on_domain(h, "romhustler.org")
                }
                "slideslive.com" => on_domain(h, "slideslivecdn.com"),
                s if s.starts_with("rapidmoviez.") || s.starts_with("rmz.") => {
                    ALL_DOMAINS.iter().any(|d| {
                        (d.starts_with("rapidmoviez.") || d.starts_with("rmz.")) && on_domain(h, d)
                    })
                }
                _ => false,
            }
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
                || (u.scheme() != "https" && self.site != "wallpaper.skins.be")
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
            match status {
                404 | 410 => return Err(Error::NotFound),
                403 if self.site == "scnlog.me" => return Err(Error::NotFound),
                401 => return Err(Error::AccountRequired),
                429 | 503 => {
                    let delay = res
                        .headers()
                        .get(header::RETRY_AFTER)
                        .and_then(|v| v.to_str().ok()?.trim().parse().ok());
                    return Err(Error::RateLimited(
                        delay.map(std::time::Duration::from_secs),
                    ));
                }
                _ => {}
            }
            let body = read_text(res)?;
            if u.path() == "/password.html" || body.contains("password_required") {
                return Err(Error::PasswordRequired);
            }
            if u.path() == "/abuse.html" {
                return Err(Error::NotFound);
            }
            if rx!(r#"g-recaptcha|cf-turnstile|captcha_required|captch4"#).is_match(&body)
                && !body.contains("Proceed to video")
            {
                return Err(Error::CaptchaRequired);
            }
            if u.path().starts_with("/login") || body.contains("login_required") {
                return Err(Error::AccountRequired);
            }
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
    fn data(&mut self, u: &Url) -> Result<Value> {
        json(&self.get(u)?.body)
    }
    fn named(&mut self, raw: &str, name: String) -> Result<()> {
        self.push(Entry::new(url(raw)?).with_name(Some(name)));
        Ok(())
    }
    fn dispatch(&mut self, u: &Url) -> Result<()> {
        match self.site {
            "save.tv" | "seedr.cc" => Err(Error::AccountRequired),
            "shorts.sex.com" => self.add(&format!("https://www.sex.com/en/shorts{}", u.path())),
            "shotzon.com" | "enagato.com" => self.shot(u),
            "urlcut.com" | "sex3.com" | "shooshtime.com" => self.short(u),
            "hoerbuch.us" => self.books(u),
            "sketchfab.com" => self.model(u),
            "rutube.ru" | "video.rutube.ru" => self.rutube(u),
            "rumble.com" => self.rumble(u),
            "sextb.net"
                if !u.path().contains('-') || !u.path().bytes().any(|b| b.is_ascii_digit()) =>
            {
                Err(Error::NotFound)
            }
            _ => {
                let p = self.get(u)?;
                let s = &p.body;
                match self.site {
                    "rokfin.com" => self.rokfin(u),
                    "romhustler.org" | "romhustler.net" => self.rom(&p),
                    "rozhlas.cz" => self.radio(&p),
                    "rtl.be" => self.rtl(&p),
                    "safego.cc" => {
                        let button = rx!(
                            r#"href=["'](https?://[^"']+)["'][^>]*>\s*<button[^>]*>\s*Proceed to video"#
                        );
                        self.add(first(button, s).ok_or(Error::NotFound)?)
                    }
                    "satdl.com" => self.sat(p),
                    "scnlog.me" => self.release(&p),
                    "sextb.net" => self.mirrors(&p),
                    "shahid.mbc.net" => Err(Error::AccountRequired),
                    "bluefishtv.com" if s.contains("That product is not available") => {
                        Err(Error::NotFound)
                    }
                    "bluefishtv.com" if s.contains("buyButton") => Err(Error::AccountRequired),

                    "wallpaper.skins.be" => self.wallpapers(&p),
                    "slideslive.com" => self.slides(&p),
                    "slushe.com" => self.gallery(&p),
                    site if site.starts_with("rapidmoviez.") || site.starts_with("rmz.") => {
                        self.movies(s)
                    }
                    _ => Err(Error::Unsupported),
                }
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
        label: "dec_pack_13",
        loopback_var: LOOPBACK_VAR,
        media: |h| on_domain(h, "slideslivecdn.com") || ALL_DOMAINS.iter().any(|d| on_domain(h, d)),
        plain_media: site == "wallpaper.skins.be",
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
