use crate::probe::Response;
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
use serde_json::Value;
use std::collections::HashSet;
use url::Url;

mod files;
mod generic;
mod media;
mod mirrors;
mod routes;
#[cfg(test)]
mod tests;
pub use generic::{decode_base64, is_auto_container, is_ftp};
pub use routes::{ALL_DOMAINS, canonical, is_container, link_id, site_host};
pub const LOOPBACK_VAR: &str = "JD_DEC_PACK_05_ALLOW_LOOPBACK";
type Web<'a> = Session<'a, dyn Api + 'a>;
type Result<T> = std::result::Result<T, Error>;

fn join(base: &Url, path: &str) -> Result<Url> {
    parse_http_url(path, Some(base)).ok_or(Error::Protocol)
}
fn required<'a>(re: &Pattern, body: &'a str) -> Result<&'a str> {
    first(re, body).ok_or(Error::Protocol)
}
fn values<'a>(re: &'a Pattern, body: &'a str) -> impl Iterator<Item = &'a str> {
    re.captures_iter(body)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
}
fn json(body: &str) -> Result<Value> {
    serde_json::from_str(body).map_err(|_| Error::Protocol)
}
fn rows(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
fn field(v: &Value) -> Result<&str> {
    v.as_str().filter(|s| !s.is_empty()).ok_or(Error::Protocol)
}
fn checked(p: Page) -> Result<Page> {
    match p.status {
        404 | 410 => Err(Error::NotFound),
        401 => Err(Error::AccountRequired),
        429 => Err(Error::RateLimited(None)),
        _ if rx!(r#"id=["']captcha(?:Input)?["']|class=["']g-recaptcha|captcha_required"#)
            .is_match(&p.body) =>
        {
            Err(Error::CaptchaRequired)
        }
        403 | 451 => Err(Error::Restricted),
        _ if !p
            .url
            .host_str()
            .is_some_and(|h| on_domain(h, "fotograf.de"))
            && (p.url.path().starts_with("/login") || p.body.contains("login_required")) =>
        {
            Err(Error::AccountRequired)
        }
        200..=299 => Ok(p),
        _ => Err(Error::Protocol),
    }
}
fn get(w: &mut Web<'_>, u: &Url) -> Result<Page> {
    checked(w.page(Method::Get, u)?)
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
            self.items.push(e);
        }
    }
    fn add(&mut self, base: &Url, raw: &str) -> Result<()> {
        self.push(Entry::new(join(base, raw)?));
        Ok(())
    }
    fn links(&mut self, p: &Page, re: &Pattern) -> Result<()> {
        for raw in values(re, &p.body) {
            self.add(&p.url, raw)?;
            if self.full() {
                break;
            }
        }
        Ok(())
    }
    fn finish(self, result: Result<()>) -> Result<Output> {
        if self.items.is_empty() {
            result?;
            return Err(Error::Empty);
        }
        if result == Err(Error::Cancelled) {
            return Err(Error::Cancelled);
        }
        let items = self
            .items
            .into_iter()
            .map(|e| {
                if self.title.is_some() {
                    e.with_package(self.title.clone())
                        .with_subdir(self.title.clone())
                } else {
                    e
                }
            })
            .collect();
        Ok(Output::finish(self.title, items, self.options.max_items).with_partial(result.err()))
    }
}
struct ScopedPost<'a> {
    api: &'a dyn Api,
    source: &'a Url,
}
impl Api for ScopedPost<'_> {
    fn get(
        &self,
        u: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
    ) -> std::io::Result<Response> {
        self.api.get(u, headers, cookie)
    }
    fn post(
        &self,
        u: &Url,
        headers: &HeaderMap,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> std::io::Result<Response> {
        if !body.is_empty() && u.origin() != self.source.origin() {
            return Err(std::io::Error::other("cross-origin form submission"));
        }
        self.api.post(u, headers, body, cookie)
    }
    fn pause(&self, wait: std::time::Duration) {
        self.api.pause(wait);
    }
}

pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output> {
    let net = Net::new(Scope {
        label: "dec_pack_05",
        loopback_var: LOOPBACK_VAR,
        media: |h| ALL_DOMAINS.iter().any(|d| on_domain(h, d)),
        plain_media: false,
    })?;
    run(url, options, cancel, &net)
}
fn run(url: &Url, options: &Options, cancel: &CancelToken, api: &dyn Api) -> Result<Output> {
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    if options.max_pages == 0 || options.max_items == 0 {
        return Err(Error::Empty);
    }
    let u = canonical(url).ok_or(Error::InvalidUrl)?;
    let Some(site) = site_host(&u) else {
        if is_auto_container(&u) {
            return Ok(Output::finish(None, vec![Entry::new(u)], options.max_items));
        }
        return Err(Error::Unsupported);
    };
    let scoped = ScopedPost { api, source: &u };
    let mut w: Web<'_> = Session::new(&scoped, Some(cancel), routes::scope(site));
    let mut out = List {
        source: &u,
        options,
        title: None,
        items: Vec::new(),
        seen: HashSet::new(),
    };
    let result = match site {
        "gamebanana.com" => files::banana(&mut w, &mut out),
        "file2.me" | "fotograf.de" => files::protected(&mut w, &mut out, site),
        "filehippo.com" | "file.karelia.ru" | "5mod-file.ru" | "4players.de" | "free-loops.com" => {
            files::download(&mut w, &mut out, site)
        }
        "filesmonster.com" => mirrors::monster(&mut w, &mut out),
        "uploadonall.com" => mirrors::multi(&mut w, &mut out),
        "gdflix.co" | "gdflix.cc" | "firsturl.de" | "gayfilesmonster.com" => {
            mirrors::redirects(&mut w, &mut out, site)
        }
        "furaffinity.net" => media::fur(&mut w, &mut out),
        "funimation.com" => media::funimation(&mut w, &mut out),
        "gamestar.de" => media::gamestar(&mut w, &mut out),
        "filmpalast.to" | "fkbae.to" | "freemoviesfull.cc" | "gaskrank.tv" | "fuskator.com"
        | "fsiblogx.com" | "fsiblog2.com" | "fsiblog.club" | "fsiblog3.club" => {
            media::page(&mut w, &mut out, site)
        }
        _ => generic::wrapped(&mut out, site),
    };
    w.check()?;
    out.finish(result)
}
