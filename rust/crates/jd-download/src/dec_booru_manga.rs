mod api;
mod html;
mod routes;
#[cfg(test)]
mod tests;

use crate::{
    crawl::{Entry, Error, Options, Output, parse_http_url, referer_headers},
    hostweb::{
        Api, Method, Net, Scope, Session,
        text::{decode, rx},
    },
    providers::on_domain,
};
use jd_form::cancel::CancelToken;
use reqwest::Url;
pub use routes::{canonical, is_container, link_id, site_host};
use serde_json::Value;
use std::collections::HashSet;

pub const LOOPBACK_VAR: &str = "JD_DEC_BOORU_MANGA_ALLOW_LOOPBACK";
pub const ALL_DOMAINS: &[&str] = &[
    "e-hentai.org",
    "exhentai.org",
    "nhentai.to",
    "nhentai.net",
    "nhentai.xxx",
    "hitomi.la",
    "hitomila.to",
    "sketch.pixiv.net",
    "pixiv.net",
    "danbooru.donmai.us",
    "gelbooru.com",
    "tbib.org",
    "booru.org",
    "safebooru.org",
    "xbooru.com",
    "rule34.xxx",
    "rule34.paheal.net",
    "sankakucomplex.com",
    "mangadex.org",
    "mangadex.cc",
    "hentai-foundry.com",
    "hentai2read.com",
    "hentairead.com",
    "webtoons.com",
    "open3dlab.com",
    "smutba.se",
    "sfmlab.com",
    "getcomics.org",
    "getcomics.info",
    "azcomix.me",
    "viewcomics.org",
    "viewcomics.co",
    "viewcomics.me",
];

fn allowed(host: &str) -> bool {
    ALL_DOMAINS.iter().any(|d| on_domain(host, d))
        || matches!(host, "sankakuapi.com" | "ltn.gold-usergeneratedcontent.net")
}
fn query(url: &Url, key: &str) -> Option<String> {
    url.query_pairs()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
}
pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output, Error> {
    let net = Net::new(Scope {
        label: "Gallery",
        loopback_var: LOOPBACK_VAR,
        media: allowed,
        plain_media: false,
    })?;
    run(&net, url, options, cancel)
}
fn run(
    api: &impl Api,
    url: &Url,
    options: &Options,
    cancel: &CancelToken,
) -> Result<Output, Error> {
    let root = canonical(url).ok_or(Error::InvalidUrl)?;
    let host = site_host(&root).ok_or(Error::InvalidUrl)?;
    let mut web = Session::new(api, Some(cancel), allowed);
    web.check()?;
    if options.max_items == 0 || options.max_pages == 0 {
        return Ok(Output::default());
    }
    if host == "gelbooru.com" {
        web.seed_domain(host, "fringeBenefits", "yup");
    }
    if host == "webtoons.com" {
        for (key, val) in [
            ("pagGDPR", "true"),
            ("atGDPR", "AD_CONSENT"),
            ("needGDPR", "false"),
        ] {
            web.seed_domain(host, key, val);
        }
    }
    if matches!(host, "exhentai.org" | "e-hentai.org") {
        web.seed_domain(host, "nw", "session");
    }
    let referer = if host == "pixiv.net" {
        address("https://www.pixiv.net/")?
    } else {
        root.clone()
    };
    let mut c = Crawler {
        web,
        root,
        host,
        referer,
        options,
        items: vec![],
        seen: HashSet::new(),
        title: None,
    };
    let result = match host {
        "mangadex.org" | "mangadex.cc" => c.manga(),
        "pixiv.net" => c.pixiv(),
        "sketch.pixiv.net" => c.sketch(),
        "sankakucomplex.com" => c.sankaku(),
        "hitomi.la" => c.hitomi(),
        "nhentai.net" | "nhentai.to" | "nhentai.xxx" => c.nhentai(),
        _ => c.html(),
    };
    c.web.check()?;
    if c.items.is_empty() {
        result?;
        return Err(Error::Empty);
    }
    Ok(Output::finish(c.title, c.items, options.max_items).with_partial(result.err()))
}
struct Crawler<'a, A: Api> {
    web: Session<'a, A>,
    root: Url,
    host: &'static str,
    referer: Url,
    options: &'a Options,
    items: Vec<Entry>,
    seen: HashSet<Url>,
    title: Option<String>,
}
fn address(raw: &str) -> Result<Url, Error> {
    parse_http_url(raw, None).ok_or(Error::Protocol)
}
fn json(raw: &str) -> Result<Value, Error> {
    serde_json::from_str(raw).map_err(|_| Error::Protocol)
}
fn field(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
impl<A: Api> Crawler<'_, A> {
    fn full(&self) -> bool {
        self.items.len() >= self.options.max_items
    }
    fn add(&mut self, raw: &str) {
        if self.full() {
            return;
        }
        if let Some(url) = parse_http_url(raw, Some(&self.root))
            && self.seen.insert(url.clone())
        {
            self.items.push(
                Entry::new(url)
                    .with_package(self.title.clone())
                    .with_subdir(self.title.clone())
                    .with_referer(Some(self.referer.clone())),
            );
        }
    }
    fn fetch(&mut self, url: &Url) -> Result<String, Error> {
        let headers = if self.host == "pixiv.net" {
            referer_headers(&self.referer)
        } else {
            http::HeaderMap::new()
        };
        let page = self.web.page_with_headers(Method::Get, url, &headers)?;
        match page.status {
            200..=299 => Ok(page.body),
            401 => Err(Error::AccountRequired),
            403 => Err(Error::Restricted),
            404 | 410 => Err(Error::NotFound),
            429 => Err(Error::RateLimited(None)),
            _ => Err(Error::Network),
        }
    }
    fn request(&mut self, raw: &str) -> Result<Value, Error> {
        json(&self.fetch(&address(raw)?)?)
    }
}
