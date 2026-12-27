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
mod files;
mod links;
mod media;
mod post;
mod routes;
#[cfg(test)]
mod tests;
pub use routes::{ALL_DOMAINS, canonical, is_container, link_id, site_host};

pub const LOOPBACK_VAR: &str = "JD_DEC_PACK_10_BASE_URL";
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
                "opendrive.com" => h == "od.lk",
                "onefootball.tv" => h == "onefootball.com",
                "upmovies.to" | "123enjoy.net" => {
                    on_domain(h, "upmovies.to") || on_domain(h, "123enjoy.net")
                }
                s if routes::blog(s) => routes::blog(h.strip_prefix("www.").unwrap_or(h)),
                _ => false,
            }
    }
    fn send(&self, u: &Url, h: &HeaderMap, body: Option<String>) -> Result<crate::probe::Response> {
        let cookie = self.cookies.header_for(u);
        match body {
            Some(data)
                if ["hash", "x-ajax-csrf-token", "x-csrf-token"]
                    .iter()
                    .any(|key| h.contains_key(*key)) =>
            {
                post::token_post(u, h, data, cookie)
            }
            Some(data) => self
                .api
                .post(u, h, data, cookie)
                .map_err(|_| Error::Network),
            None => self.api.get(u, h, cookie).map_err(|_| Error::Network),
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
                || u.scheme() != "https"
            {
                return Err(Error::Unsupported);
            }
            let res = self.send(&u, headers, post.take())?;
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
                400 | 404 | 410 => return Err(Error::NotFound),
                401 => return Err(Error::AccountRequired),
                403 if matches!(self.site, "myzuka.club" | "oii.io") => {
                    return Err(Error::NotFound);
                }
                429 | 503 => {
                    return Err(Error::RateLimited(
                        res.headers()
                            .get(header::RETRY_AFTER)
                            .and_then(|v| v.to_str().ok()?.parse().ok())
                            .map(std::time::Duration::from_secs),
                    ));
                }
                500 if self.site == "newlunarrepublic.fr" => return Err(Error::NotFound),
                _ => {}
            }
            if self.site == "orangedox.com" && status == 200 && self.attachment(&u, res.headers()) {
                return Ok(Page {
                    url: u,
                    body: String::new(),
                    location: None,
                });
            }
            let body = read_text(res)?;
            if rx!(r#"name=["'](?:pwd|password)["']|password_required"#).is_match(&body) {
                return Err(Error::PasswordRequired);
            }
            let account_gate = rx!(
                r"You must be logged in, and at least 18 years|login_required|To access the exclusive category you need to purchase"
            ).is_match(&body);
            if u.path().starts_with("/login") || account_gate {
                return Err(Error::AccountRequired);
            }
            if !routes::blog(self.site)
                && rx!(r#"class=["'](?:g-recaptcha|cf-turnstile|h-captcha)|captcha_required"#)
                    .is_match(&body)
            {
                return Err(Error::CaptchaRequired);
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
    fn dispatch(&mut self, u: &Url) -> Result<()> {
        match self.site {
            s if routes::wrapper(s) => self.unwrap_link(u),
            "nifteam.info" if u.path().eq_ignore_ascii_case("/link.php") => {
                let (_, file) = u
                    .query()
                    .and_then(|q| q.split_once('='))
                    .ok_or(Error::InvalidUrl)?;
                self.add(&format!(
                    "https://download.nifteam.info/Download/Anime/{file}"
                ))
            }
            "odrive.com" => self.odrive(u),
            "opendrive.com" | "od.lk" => self.open_drive(u),
            "orangedox.com" => self.orange(u),
            "onefootball.com" | "onefootball.tv" => self.football(u),
            "nfile.cc" => self.short(u),
            "onlyspanking.video" | "onlyspanking.org" if u.path().starts_with("/vfile/") => {
                self.short(u)
            }
            "nima4k.org" => self.nima(u),
            "1ink.cc" | "1link.live" | "cuturl.cc" => self.ink(u),
            "naughtyamerica.com" => self.scene(u),
            s if routes::blog(s) => self.post_links(u),
            _ => {
                let p = self.get(u)?;
                match self.site {
                    "myspace.com" => self.photos(p),
                    "mywikifeet.com" => self.gallery(&p.body),
                    "myzuka.club" => self.tracks(&p),
                    "newgrounds.com" => self.art(&p),
                    "newlunarrepublic.fr" => self.episodes(&p),
                    "scene-rls.com" | "scene-rls.net" => self.nfo(p),
                    "nifteam.info" => self.anime(&p),
                    "novelcool.com" => self.novel(&p),
                    "newalbumreleases.net" => self.releases(&p),
                    "nzbking.com" if p.body.contains("<h1>Nothing found") => Err(Error::NotFound),
                    "nzbking.com" => {
                        if rx!(r#"action=["']/nzb/["']"#).is_match(&p.body) {
                            Err(Error::Unsupported)
                        } else {
                            Err(Error::Protocol)
                        }
                    }
                    "oii.io" => self.oii(&p),
                    "153news.net" => self.news(&p),
                    "upmovies.to" | "123enjoy.net" => self.mirrors(&p),
                    "onlyspanking.video" | "onlyspanking.org" => self.exclusive(&p),
                    "oracle.com" => self.oracle(&p),
                    _ => Err(Error::Unsupported),
                }
            }
        }
    }
}
fn ajax(u: &Url) -> HeaderMap {
    let mut h = referer_headers(u);
    h.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/x-www-form-urlencoded"),
    );
    h.insert(
        header::ACCEPT,
        HeaderValue::from_static("application/json, text/javascript, */*; q=0.01"),
    );
    h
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
        label: "dec_pack_10",
        loopback_var: LOOPBACK_VAR,
        media: |h| ALL_DOMAINS.iter().any(|d| on_domain(h, d)),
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
            if e.package.is_none() && e.subdir.is_none() {
                e.with_package(c.title.clone()).with_subdir(c.title.clone())
            } else {
                e
            }
        })
        .collect();
    Ok(Output::finish(c.title, items, options.max_items).with_partial(result.err()))
}
