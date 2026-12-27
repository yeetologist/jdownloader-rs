use crate::{
    crawl::{
        Entry, Error, Options, Output, extract_plaintext_urls, parse_http_url, referer_headers,
    },
    hostweb::{
        Api, CookieJar, Net, Scope, read_text, redirect,
        text::{Pattern, decode, first, rx, size, url_name},
    },
    providers::on_domain,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use serde_json::Value;
use std::collections::HashSet;
use url::Url;

mod aes {
    include!("dec_cloud_folders/aes.rs");
}
mod api;
mod media;
mod pages;
mod routes;
mod short;
#[cfg(test)]
mod tests;
mod web;
pub use routes::{ALL_DOMAINS, canonical, is_container, link_id, site_host};
pub const LOOPBACK_VAR: &str = "JD_DEC_PACK_02_ALLOW_LOOPBACK";
type Result<T> = std::result::Result<T, Error>;

pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output> {
    let net = Net::new(Scope {
        label: "dec_pack_02",
        loopback_var: LOOPBACK_VAR,
        media: web::allowed,
        plain_media: false,
    })?;
    run(url, options, cancel, &net)
}

struct State<'a> {
    site: &'static str,
    start: Url,
    options: &'a Options,
    cancel: &'a CancelToken,
    api: &'a dyn Api,
    cookies: CookieJar,
    pages: usize,
    title: Option<String>,
    seen: HashSet<Url>,
    items: Vec<Entry>,
}
fn run(url: &Url, options: &Options, cancel: &CancelToken, api: &dyn Api) -> Result<Output> {
    let site = site_host(url).ok_or(Error::InvalidUrl)?;
    let start = canonical(url).ok_or(Error::InvalidUrl)?;
    let mut s = State {
        site,
        start: start.clone(),
        options,
        cancel,
        api,
        cookies: CookieJar::default(),
        pages: 0,
        title: None,
        seen: HashSet::new(),
        items: Vec::new(),
    };
    s.check()?;
    if options.max_items == 0 {
        return Err(Error::Empty);
    }
    let result = match site {
        "jdownloader.org" => short::cnl(&mut s, &start),
        "boards.4chan.org" => api::board(&mut s, &start),
        "civitai.com" => api::civitai(&mut s, &start),
        "cd-vs.com" => media::cdvs(&mut s, &start),
        "ceskatelevize.cz" => media::ceska(&mut s, &start),
        "ukdevilz.com" | "novids.com" => {
            s.add(&format!("https://vk.ru/video{}", leaf(&start)), None)
        }
        _ => s.visit(start),
    };
    s.check()?;
    if s.items.is_empty() {
        result?;
        return Err(Error::Empty);
    }
    Ok(Output::finish(s.title, s.items, options.max_items).with_partial(result.err()))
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
            self.items.push(item.with_package(self.title.clone()));
        }
    }
    fn add(&mut self, raw: &str, name: Option<String>) -> Result<()> {
        let url = join(&self.start, raw)?;
        self.push(Entry::new(url).with_name(name));
        Ok(())
    }
    fn visit(&mut self, start: Url) -> Result<()> {
        if self.site == "comunidadmontepinar.es" {
            self.cookies.set_domain(self.site, "addtl_consent", "1~");
        }
        let Some((url, body)) = self.fetch(start, None)? else {
            return Ok(());
        };
        match self.site {
            "chip.de" | "chip.eu" => api::chip(self, &url, &body),
            "blogger.com" => api::blogger(self, &body),
            "comunidadmontepinar.es" => media::montepinar(self, &url, &body),
            "mat6tube.com" | "noodlemagazine.com" | "exporntoons.net" => {
                media::noodle(self, &url, &body)
            }
            "blog.jav4you.com"
            | "burningseries.ac"
            | "byte.to"
            | "cadooz.com"
            | "camhub.cc"
            | "camshowdownload.com"
            | "camvault.xyz"
            | "chauthanh.info"
            | "classiccinemaonline.com"
            | "canna-power.to" => pages::extract(self, &url, &body),
            _ => short::extract(self, &url, &body),
        }
    }
}

fn leaf(url: &Url) -> &str {
    url.path()
        .trim_matches('/')
        .rsplit('/')
        .next()
        .map_or("", |s| s)
}
fn join(base: &Url, raw: &str) -> Result<Url> {
    parse_http_url(raw, Some(base)).ok_or(Error::Protocol)
}
fn absolute(raw: &str) -> Result<Url> {
    parse_http_url(raw, None).ok_or(Error::Protocol)
}
fn field<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(Error::Protocol)
}
fn list<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    v[key].as_array().into_iter().flatten()
}
fn json(body: &str) -> Result<Value> {
    serde_json::from_str(body).map_err(|_| Error::Protocol)
}
fn matches<'a>(re: &'a Pattern, body: &'a str) -> impl Iterator<Item = &'a str> {
    re.captures_iter(body)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
}
fn title(body: &str) -> Option<String> {
    first(rx!(r"<title[^>]*>\s*(.*?)\s*</title>"), body).map(decode)
}
fn b64(raw: &str) -> Result<Vec<u8>> {
    STANDARD.decode(raw.trim()).map_err(|_| Error::Protocol)
}
fn decoded(raw: &str) -> Result<String> {
    String::from_utf8(b64(raw)?).map_err(|_| Error::Protocol)
}
