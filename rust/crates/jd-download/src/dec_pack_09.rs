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
use http::{HeaderValue, header};
use jd_form::cancel::CancelToken;
use serde_json::Value;
use std::collections::HashSet;
use url::Url;

mod media;
mod mirrors;
mod pages;
mod routes;
#[cfg(test)]
mod tests;
use routes::Site;
pub use routes::{ALL_DOMAINS, canonical, is_container, link_id, site_host};
pub const LOOPBACK_VAR: &str = "JD_DEC_PACK_09_BASE_URL";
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
    site: Site,
    source: &'a Url,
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
    fn allowed(&self, u: &Url) -> bool {
        if self.site == Site::Metalink {
            return u.origin() == self.source.origin();
        }
        u.host_str().is_some_and(self.site.scope())
    }
    fn get(&mut self, u: &Url) -> Result<Page> {
        self.request(u, None, true)
    }
    fn request(&mut self, start: &Url, mut post: Option<String>, follow: bool) -> Result<Page> {
        let mut u = start.clone();
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            if !self.allowed(&u) || u.scheme() != "https" || u.port().is_some() {
                return Err(Error::Restricted);
            }
            let mut headers = referer_headers(self.source);
            if post.is_some() || u.path().ends_with("/ajax") {
                headers.insert(
                    "x-requested-with",
                    HeaderValue::from_static("XMLHttpRequest"),
                );
            }
            let cookie = self.cookies.header_for(&u);
            let res = if let Some(data) = post.take() {
                self.api.post(&u, &headers, data, cookie)
            } else {
                self.api.get(&u, &headers, cookie)
            }
            .map_err(|_| Error::Network)?;
            self.cookies.absorb(&u, res.headers());
            if let Some(target) = redirect(res.status(), res.headers(), &u) {
                let next = target?;
                let next = url(next.as_str())?;
                if follow && self.allowed(&next) {
                    u = next;
                    continue;
                }
                return Ok(Page {
                    url: u,
                    body: String::new(),
                    location: Some(next),
                });
            }
            let status = res.status().as_u16();
            match status {
                404 | 410 => return Err(Error::NotFound),
                400 if self.site == Site::Fans => return Err(Error::NotFound),
                429 | 503 => {
                    return Err(Error::RateLimited(
                        res.headers()
                            .get(header::RETRY_AFTER)
                            .and_then(|v| v.to_str().ok()?.parse().ok())
                            .map(std::time::Duration::from_secs),
                    ));
                }
                _ => (),
            }
            let body = read_text(res)?;
            check(self.site, &u, status, &body)?;
            return Ok(Page {
                url: u,
                body,
                location: None,
            });
        }
        Err(Error::Protocol)
    }
    fn dispatch(&mut self) -> Result<()> {
        let u = self.source;
        match self.site {
            Site::Art | Site::Area | Site::Moon => Err(Error::AccountRequired),
            Site::Pik => Err(Error::CaptchaRequired),
            Site::Spass => self.spass(u),
            Site::Model => {
                let lang = self.get(&url("https://www.model-kartei.de/l.php?l=en")?)?;
                if lang.url.path() == u.path() {
                    self.gallery(&lang)
                } else {
                    let p = self.get(u)?;
                    self.gallery(&p)
                }
            }
            Site::Music => self.music(u),
            Site::Mik => self.mik(u),
            Site::Link if !leaf(u).bytes().any(|b| b.is_ascii_uppercase()) => Err(Error::NotFound),
            Site::Mixlr if rx!(r"^/[^/]+/(chat|embed|crowd)").is_match(u.path()) => {
                Err(Error::NotFound)
            }
            _ => {
                let p = self.request(u, None, self.site != Site::Fans)?;
                if let Some(target) = p.location {
                    if !matches!(
                        self.site,
                        Site::Fans
                            | Site::Line
                            | Site::Link
                            | Site::Ace
                            | Site::Mirrored
                            | Site::Multi
                    ) {
                        return Err(Error::Restricted);
                    }
                    let password = (self.site == Site::Fans).then(|| "filmfans.org".to_owned());
                    self.push(Entry::new(target).with_password(password));
                    return Ok(());
                }
                self.page(&p)
            }
        }
    }
    fn page(&mut self, p: &Page) -> Result<()> {
        match self.site {
            Site::Fans => Err(Error::NotFound),
            Site::Mdh if p.body.contains("sitekey") => Err(Error::CaptchaRequired),
            Site::Mdh => Err(Error::Protocol),
            Site::Link | Site::Line => self.forward(p),
            Site::Ccc => self.ccc(p),
            Site::Metalink => self.metalink(p),
            Site::Rip => self.rip(p),
            Site::Cima => self.cima(p),
            Site::Sims => self.gallery(p),
            Site::Mail => self.mail(p),
            Site::Ace => self.ace(p),
            Site::Mirrored => self.mirrored(p),
            Site::Multi => self.multi(p),
            Site::Mixlr => self.mixlr(p),
            Site::Mixotic => self.mixotic(p),
            Site::Mass => self.mass(p),
            _ => Err(Error::Unsupported),
        }
    }
}
fn check(site: Site, u: &Url, status: u16, s: &str) -> Result<()> {
    let offline = match site {
        Site::Sims => rx!(r"Content Not Found|This thread has been deleted by"),
        Site::Ace | Site::Mirrored => rx!(
            r"Links Unavailable|Error - Link disabled|Unfortunately, the link you have clicked is not available|Sorry, an error occured"
        ),
        Site::Multi => rx!(
            r#"The file does not exist any more|The server returned a "404 Not Found"|Oops! An Error Occurred|>\s*(File not found|No link currently available)"#
        ),
        Site::Model => rx!(r"Sorry, the gallery does not contain any pictures"),
        Site::Spass => rx!(r"404 - SEITE NICHT GEFUNDEN"),
        Site::Mass => {
            rx!(r"Clip nicht gefunden|>Error 404<|Die angeforderte Seite wurde nicht gefunden")
        }
        Site::Mail => {
            rx!(r"photo-catalog_nofound|b-catalog__photo-notfound|class=oranzhe><b>Ошибка")
        }
        Site::Mixotic => rx!(
            r"The article cannot be found|An error has occurred|Sorry, this page is not existing|<title>Error - Page not found</title>"
        ),
        _ => rx!(r"<title>404</title>"),
    };
    if offline.is_match(s) {
        return Err(Error::NotFound);
    }
    if rx!(r#"l-button_password|password_required|name=["'](?:folder_)?password["']"#).is_match(s) {
        return Err(Error::PasswordRequired);
    }
    let captcha = rx!(
        r#"g-recaptcha|h-captcha|cf-turnstile|captcha_required|id=["'](captcha|reCaptchaForm|protection)["']"#
    );
    if captcha.is_match(s) {
        return Err(Error::CaptchaRequired);
    }
    if status == 401
        || u.path().starts_with("/login")
        || s.contains("login_required")
        || s.contains("This sedcard ist set to private")
        || status == 403 && site == Site::Mass
    {
        return Err(Error::AccountRequired);
    }
    match status {
        403 | 451 => Err(Error::Restricted),
        200..=299 => Ok(()),
        _ => Err(Error::Protocol),
    }
}
pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output> {
    let u = canonical(url).ok_or(Error::InvalidUrl)?;
    let (site, _) = routes::route(&u).ok_or(Error::InvalidUrl)?;
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    if options.max_pages == 0 || options.max_items == 0 {
        return Err(Error::Empty);
    }
    let api = Net::new(Scope {
        label: "dec_pack_09",
        loopback_var: LOOPBACK_VAR,
        media: if site == Site::Metalink {
            |_| true
        } else {
            site.scope()
        },
        plain_media: false,
    })?;
    let mut c = Crawler {
        site,
        source: &u,
        api: &api,
        options,
        cancel,
        cookies: CookieJar::default(),
        items: Vec::new(),
        seen: HashSet::new(),
        title: None,
    };
    let result = c.dispatch();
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
