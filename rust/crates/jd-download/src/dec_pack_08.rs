use crate::{
    crawl::{
        Entry, Error, Options, Output, extract_href_urls, extract_plaintext_urls, parse_http_url,
        referer_headers,
    },
    hostweb::{
        Api, CookieJar, Method, Net, Page, Scope, Session, read_text, redirect,
        text::{Pattern, decode, first, rx, size, url_name},
    },
    providers::on_domain,
};
use http::{HeaderMap, HeaderValue};
use jd_form::cancel::CancelToken;
use serde_json::Value;
use std::collections::HashSet;
use url::Url;
mod collections;
mod kino;
mod links;
mod media;
mod pages;
mod routes;
#[cfg(test)]
mod tests;
use routes::Site;
pub use routes::{ALL_DOMAINS, canonical, is_container, link_id, site_host};
pub const LOOPBACK_VAR: &str = "JD_DEC_PACK_08_BASE_URL";
type Result<T> = std::result::Result<T, Error>;
type Web<'a> = Session<'a, dyn Api + 'a>;

fn join(base: &Url, path: &str) -> Result<Url> {
    parse_http_url(path, Some(base)).ok_or(Error::Protocol)
}
fn required<'a>(re: &Pattern, s: &'a str) -> Result<&'a str> {
    first(re, s).ok_or(Error::Protocol)
}
fn values<'a>(re: &'a Pattern, s: &'a str) -> impl Iterator<Item = &'a str> {
    re.captures_iter(s)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
}
fn json(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| Error::Protocol)
}
fn rows(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
fn label(s: &str) -> String {
    decode(s.trim())
}
fn title(body: &str) -> Option<String> {
    first(rx!(r"<title>\s*([^<]+)</title>"), body).map(label)
}
fn og(body: &str) -> Option<String> {
    first(
        rx!(r#"property=["']og:title["'][^>]*content=["']([^"']+)"#),
        body,
    )
    .map(label)
}
fn last(u: &Url) -> &str {
    u.path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
}
fn checked(p: Page) -> Result<Page> {
    match p.status {
        404 | 410 => Err(Error::NotFound),
        401 => Err(Error::AccountRequired),
        _ if p.url.path().contains("/login")
            || p.body
                .contains("Контент только для зарегистрированных пользователей") =>
        {
            Err(Error::AccountRequired)
        }
        _ if p.body.contains("folder-unlock-form") || p.body.contains("password_submit") => {
            Err(Error::PasswordRequired)
        }
        _ if rx!(r#"captcha-form|captcha_submit|class=["'](?:g-recaptcha|cf-turnstile)"#)
            .is_match(&p.body) =>
        {
            Err(Error::CaptchaRequired)
        }
        403 | 451 => Err(Error::Restricted),
        200..=299 => Ok(p),
        _ => Err(Error::Protocol),
    }
}
fn get(w: &mut Web<'_>, u: &Url) -> Result<Page> {
    checked(w.page(Method::Get, u)?)
}
fn ajax(w: &mut Web<'_>, base: &Url, path: &str, method: Method) -> Result<Page> {
    let u = join(base, path)?;
    if u.origin() != base.origin() {
        return Err(Error::Restricted);
    }
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    checked(w.page_with_headers(method, &u, &headers)?)
}

struct List<'a> {
    source: &'a Url,
    options: &'a Options,
    title: Option<String>,
    items: Vec<Entry>,
    seen: HashSet<Url>,
}
impl List<'_> {
    fn full(&self) -> bool {
        self.items.len() >= self.options.max_items
    }
    fn push(&mut self, e: Entry) {
        if !self.full() && self.seen.insert(e.url.clone()) {
            self.items.push(
                e.with_package(self.title.clone())
                    .with_subdir(self.title.clone()),
            );
        }
    }
    fn add(&mut self, base: &Url, path: &str) -> Result<()> {
        self.push(Entry::new(join(base, path)?));
        Ok(())
    }
    fn finish(self, res: Result<()>) -> Result<Output> {
        if self.items.is_empty() {
            res?;
            return Err(Error::Empty);
        }
        Ok(Output::finish(self.title, self.items, self.options.max_items).with_partial(res.err()))
    }
}
pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output> {
    let net = Net::new(Scope {
        label: "dec_pack_08",
        loopback_var: LOOPBACK_VAR,
        media: |h| h == "wcps.t-online.de" || ALL_DOMAINS.iter().any(|d| on_domain(h, d)),
        plain_media: false,
    })?;
    run(url, options, cancel, &net)
}
fn run(url: &Url, options: &Options, cancel: &CancelToken, api: &dyn Api) -> Result<Output> {
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    if options.max_items == 0 || options.max_pages == 0 {
        return Err(Error::Empty);
    }
    let u = canonical(url).ok_or(Error::InvalidUrl)?;
    let site = routes::kind(&u).ok_or(Error::InvalidUrl)?;
    let mut w = Session::new(api, Some(cancel), site.scope());
    let mut out = List {
        source: &u,
        options,
        title: None,
        items: vec![],
        seen: HashSet::new(),
    };
    let result = match site {
        Site::Jules | Site::Leech => Err(Error::AccountRequired),
        Site::LiveMe => Err(Error::Unsupported),
        Site::Short | Site::Leit | Site::Spy | Site::TapeShort => {
            links::short(&mut w, &mut out, site)
        }
        Site::Lez => links::lez(&mut out),
        Site::Library => collections::library(&mut w, &mut out),
        Site::Magenta => media::magenta(&mut w, &mut out),
        Site::Music if u.path().starts_with("/cp/") => Err(Error::AccountRequired),
        _ => {
            let p = get(&mut w, &u)?;
            match site {
                Site::Jump => collections::jump(&mut w, &mut out, &p),
                Site::Forum => collections::forum(&mut w, &mut out, p),
                Site::Manga => collections::manga(&mut w, &mut out, &p),
                Site::Tape => media::tape(&mut w, &mut out, &p),
                Site::Stream => media::stream(&mut w, &mut out, &p),
                Site::Kinos | Site::Kinox => kino::crawl(&mut w, &mut out, &p),
                Site::Lock => links::lock(&mut w, &mut out, &p),
                Site::Keep => links::keep(&mut w, &mut out, p),
                Site::Lite => pages::lite(&mut w, &mut out, p),
                _ => pages::extract(&mut out, &p, site),
            }
        }
    };
    w.check()?;
    out.finish(result)
}
