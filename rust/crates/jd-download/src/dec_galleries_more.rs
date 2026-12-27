mod access;
mod albums;
mod galleries;
mod redirects;
mod routes;
#[cfg(test)]
mod tests;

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
use reqwest::Url;
use std::collections::{HashSet, VecDeque};

pub use routes::{ALL_DOMAINS, canonical, is_container, link_id, site_host};
pub const LOOPBACK_VAR: &str = "JD_DEC_GALLERIES_MORE_ALLOW_LOOPBACK";

pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output, Error> {
    let net = Net::new(Scope {
        label: "Gallery",
        loopback_var: LOOPBACK_VAR,
        media: routes::allowed,
        plain_media: false,
    })?;
    run(&net, url, options, cancel)
}

struct Gallery<'a> {
    web: Session<'a, dyn Api + 'a>,
    host: &'static str,
    root: Url,
    options: &'a Options,
    package: Option<String>,
    password: Option<String>,
    imgsrc_user: Option<String>,
    imgsrc_token: Option<String>,
    items: Vec<Entry>,
    seen: HashSet<Url>,
    queue: VecDeque<Url>,
    scheduled: HashSet<Url>,
    page: usize,
}

fn run(api: &dyn Api, url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output, Error> {
    let host = site_host(url).ok_or(Error::InvalidUrl)?;
    let root = canonical(url).ok_or(Error::InvalidUrl)?;
    let allowed: fn(&str) -> bool = match host {
        "abload.de" => |h| matches!(h, "abload.de" | "www.abload.de"),
        "imgsrc.ru" => |h| {
            matches!(
                h,
                "imgsrc.ru"
                    | "imgsrc.ro"
                    | "imgsrc.su"
                    | "www.imgsrc.ru"
                    | "www.imgsrc.ro"
                    | "www.imgsrc.su"
                    | "dlp.imgsrc.ru"
            )
        },
        _ => routes::allowed,
    };
    let mut g = Gallery {
        web: Session::new(api, Some(cancel), allowed),
        host,
        root,
        options,
        package: None,
        password: None,
        imgsrc_user: None,
        imgsrc_token: None,
        items: vec![],
        seen: HashSet::new(),
        queue: VecDeque::new(),
        scheduled: HashSet::new(),
        page: 0,
    };
    g.web.check()?;
    if options.max_pages == 0 || options.max_items == 0 {
        return Err(Error::Empty);
    }
    let result = g.collect();
    g.web.check()?;
    if g.items.is_empty() {
        result?;
        return Err(Error::Protocol);
    }
    Ok(Output::finish(g.package, g.items, options.max_items).with_partial(result.err()))
}

fn join(base: &Url, raw: &str) -> Result<Url, Error> {
    parse_http_url(raw, Some(base)).ok_or(Error::Protocol)
}
fn leaf(u: &Url) -> &str {
    u.path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .map_or("", |s| s)
}
fn values<'a>(re: &'a Pattern, html: &'a str) -> impl Iterator<Item = &'a str> {
    re.captures_iter(html)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
}

impl Gallery<'_> {
    fn collect(&mut self) -> Result<(), Error> {
        match self.host {
            "abbywinters.com" | "parteeey.de" => return Err(Error::AccountRequired),
            "spanking.photos" if self.root.path().starts_with("/vfile/") => {
                return self.redirect_link(&self.root.clone());
            }
            "urlgalleries.com" => {
                if self.prepare_redirects()? {
                    return Ok(());
                }
            }
            "eroprofile.com" => self.web.seed_domain(self.host, "lang", "en"),
            _ => (),
        }
        self.schedule(self.root.clone());
        while let Some(url) = self.queue.pop_front() {
            if self.page >= self.options.max_pages || self.full() {
                break;
            }
            self.page += 1;
            let mut headers = HeaderMap::new();
            if matches!(self.host, "urlgalleries.com" | "eroprofile.com") {
                headers.insert(
                    header::ACCEPT_LANGUAGE,
                    HeaderValue::from_static(if self.host == "urlgalleries.com" {
                        "en-gb, en;q=0.9"
                    } else {
                        "en-us,en;q=0.5"
                    }),
                );
            }
            let page = self.web.page_with_headers(Method::Get, &url, &headers)?;
            let p = self.access(page)?;
            let before = self.items.len();
            match self.host {
                "animegalleries.net" => self.anime(&p),
                "imagevenue.com" | "imagepond.net" => self.album(&p)?,
                "eroprofile.com" => self.profile(&p)?,
                "imgsrc.ru" => self.imgsrc(&p)?,
                "urlgalleries.com" => self.redirect_gallery(&p)?,
                "sxypix.com" => self.sxy(&p)?,
                _ => self.single(&p)?,
            }
            if self.items.len() == before && self.host != "eroprofile.com" {
                break;
            }
        }
        Ok(())
    }
    fn schedule(&mut self, u: Url) {
        let mut key = u.clone();
        if self.host == "imgsrc.ru" {
            key.set_query(None);
        }
        if self.scheduled.len() < self.options.max_pages && self.scheduled.insert(key) {
            self.queue.push_back(u);
        }
    }
    fn title(&mut self, v: &str) {
        if self.package.is_none() && !v.trim().is_empty() {
            self.package = Some(decode(v.trim()));
        }
    }
    fn full(&self) -> bool {
        self.items.len() >= self.options.max_items
    }
    fn add(&mut self, p: &Page, raw: &str, name: Option<String>, bytes: Option<u64>, refer: bool) {
        if !self.full()
            && let Some(url) = parse_http_url(raw, Some(&p.url))
            && self.seen.insert(url.clone())
        {
            self.items.push(
                Entry::new(url)
                    .with_name(name)
                    .with_size(bytes)
                    .with_package(self.package.clone())
                    .with_password(self.password.clone())
                    .with_referer(refer.then(|| p.url.clone())),
            );
        }
    }
}
