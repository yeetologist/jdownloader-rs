mod albums;
mod html;
mod links;
mod photobucket;
#[cfg(test)]
mod tests;

use crate::{
    crawl::{Entry, Error, Options, Output, parse_http_url},
    hostweb::{
        Api, Method, Net, Page, Scope, Session,
        text::{decode, first, rx},
    },
    providers::on_domain,
};
use http::HeaderMap;
use jd_form::cancel::CancelToken;
use reqwest::Url;
use std::collections::HashSet;

pub use links::{ALL_DOMAINS, canonical, is_container, link_id, site_host};
pub const LOOPBACK_VAR: &str = "JD_DEC_GALLERIES_TOP_ALLOW_LOOPBACK";

pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output, Error> {
    let net = Net::new(Scope {
        label: "Gallery",
        loopback_var: LOOPBACK_VAR,
        media: links::allowed,
        plain_media: false,
    })?;
    run(&net, url, options, cancel)
}

struct Gallery<'a> {
    web: Session<'a, dyn Api + 'a>,
    host: &'static str,
    root: Url,
    package: Option<String>,
    items: Vec<Entry>,
    seen: HashSet<Url>,
    pages: usize,
    limit: usize,
}

fn run(api: &dyn Api, url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output, Error> {
    let mut g = Gallery {
        web: Session::new(api, Some(cancel), links::allowed),
        host: site_host(url).ok_or(Error::InvalidUrl)?,
        root: canonical(url).ok_or(Error::InvalidUrl)?,
        package: None,
        items: vec![],
        seen: HashSet::new(),
        pages: options.max_pages,
        limit: options.max_items,
    };
    g.web.check()?;
    if g.done() {
        return Err(Error::Empty);
    }
    let result = match g.host {
        "imagebam.com" if url.host_str().is_some_and(|h| h.starts_with("thumbs")) => {
            let mut image = g.root.clone();
            image
                .set_host(Some("www.imagebam.com"))
                .map_err(|_| Error::InvalidUrl)?;
            g.items.push(Entry::new(image));
            Ok(())
        }
        "imgur.com" => g.imgur(),
        "cyberdrop.cr" => g.cyberdrop(),
        "goonbox.cr" | "putmega.com" => g.church(),
        "photobucket.com" => g.photobucket(),
        _ => g.html(),
    };
    g.web.check()?;
    if g.items.is_empty() {
        return Err(result.err().unwrap_or(Error::Empty));
    }
    Ok(Output::finish(g.package, g.items, g.limit).with_partial(result.err()))
}

fn join(base: &Url, path: &str) -> Result<Url, Error> {
    parse_http_url(path, Some(base)).ok_or(Error::Protocol)
}
fn leaf(url: &Url) -> &str {
    url.path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
}

impl Gallery<'_> {
    fn done(&self) -> bool {
        self.pages == 0 || self.items.len() >= self.limit
    }
    fn fetch(&mut self, url: &Url, method: Method, headers: &HeaderMap) -> Result<Page, Error> {
        self.pages = self.pages.checked_sub(1).ok_or(Error::Empty)?;
        let page = self.web.page_with_headers(method, url, headers)?;
        match page.status {
            404 | 410 => Err(Error::NotFound),
            401 => Err(Error::AccountRequired),
            403 | 451 => Err(Error::Restricted),
            200..=299 => Ok(page),
            _ => Err(Error::Network),
        }
    }
    fn get(&mut self, url: &Url) -> Result<Page, Error> {
        self.fetch(url, Method::Get, &HeaderMap::new())
    }
    fn title(&mut self, title: &str) {
        if self.package.is_none() && !title.trim().is_empty() {
            self.package = Some(decode(title.trim()));
        }
    }
    fn add(&mut self, base: &Url, raw: &str, name: Option<&str>, size: Option<u64>, refer: bool) {
        if self.items.len() >= self.limit {
            return;
        }
        if let Some(url) = parse_http_url(raw, Some(base))
            && self.seen.insert(url.clone())
        {
            self.items.push(
                Entry::new(url)
                    .with_name(name.map(decode))
                    .with_size(size)
                    .with_package(self.package.clone())
                    .with_referer(refer.then(|| base.clone())),
            );
        }
    }
}
