mod api;
mod comics;
mod galleries;
mod hanime;
mod manga;
mod routes;
#[cfg(test)]
mod tests;
use crate::{
    crawl::{Entry, Error, Options, Output, parse_http_url},
    hostweb::{
        Api, Method, Net, Page, Scope, Session,
        text::{Pattern, decode, first, rx},
    },
    providers::on_domain,
};
use jd_form::cancel::CancelToken;
use reqwest::Url;
pub use routes::{canonical, is_container, link_id, site_host};
use std::collections::HashSet;
pub const LOOPBACK_VAR: &str = "JD_DEC_MANGA_COMICS_MORE_ALLOW_LOOPBACK";
pub const ALL_DOMAINS: &[&str] = &[
    "genshin.hoyoverse.com",
    "manga-tx.com",
    "fanfox.net",
    "mangafox.com",
    "mangafox.me",
    "mangafox.mobi",
    "mangafox.la",
    "mangahome.com",
    "mangakoi.com",
    "mangahost.com",
    "mangahost4.com",
    "mangahost.net",
    "mangahost.me",
    "mangahost.org",
    "mangahost.cc",
    "yesmangas.net",
    "mangahosts.com",
    "mangahost1.com",
    "mangahost2.com",
    "mangahosted.com",
    "mangakakalot.gg",
    "mangakakalot.com",
    "mangareader.to",
    "mangatown.com",
    "unionmangas.com",
    "unionmangas.net",
    "unionmangas.top",
    "unionleitor.top",
    "wiemanga.com",
    "comic-walker.com",
    "newcomic.info",
    "readallcomics.com",
    "readcomicsonline.ru",
    "zipcomic.com",
    "readmng.com",
    "hentai.animestigma.com",
    "hentaidude.com",
    "hanime.tv",
    "ilikecomix.com",
];

fn allowed(host: &str) -> bool {
    ALL_DOMAINS.iter().any(|d| on_domain(host, d))
        || host == "sg-public-api-static.hoyoverse.com"
        || on_domain(host, "nicovideo.jp")
        || on_domain(host, "nicoseiga.jp")
}
pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output, Error> {
    let net = Net::new(Scope {
        label: "Comics",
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
    let web = Session::new(api, Some(cancel), allowed);
    web.check()?;
    if options.max_items == 0 || options.max_pages == 0 {
        return Ok(Output::default());
    }
    let mut c = Crawler {
        web,
        host,
        referer: root.clone(),
        root,
        options,
        items: vec![],
        seen: HashSet::new(),
        title: None,
    };
    let result = c.start();
    c.web.check()?;
    if c.items.is_empty() {
        result?;
        return Err(Error::Empty);
    }
    Ok(Output::finish(c.title, c.items, options.max_items).with_partial(result.err()))
}

struct Crawler<'a, A: Api> {
    web: Session<'a, A>,
    host: &'static str,
    root: Url,
    referer: Url,
    options: &'a Options,
    items: Vec<Entry>,
    seen: HashSet<Url>,
    title: Option<String>,
}
fn values<'a>(pattern: &'a Pattern, html: &'a str) -> Vec<&'a str> {
    pattern
        .captures_iter(html)
        .filter_map(|c| c.get(1).map(|m| m.as_str().trim()))
        .collect()
}
fn title(html: &str) -> Option<&str> {
    first(rx!(r#"og:title["'][^>]*content\s*=\s*["']([^"']+)"#), html)
}
fn extension(raw: &str) -> &str {
    raw.split(['?', '#'])
        .next()
        .and_then(|s| s.rsplit_once('.'))
        .map(|(_, e)| e)
        .filter(|e| !e.is_empty() && e.len() <= 8 && e.bytes().all(|c| c.is_ascii_alphanumeric()))
        .map_or("jpg", |e| e)
}
fn digits(n: usize) -> usize {
    n.to_string().len()
}
fn last(path: &str) -> &str {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .map_or("", |s| s)
}
impl<A: Api> Crawler<'_, A> {
    fn start(&mut self) -> Result<(), Error> {
        let mut target = self.root.clone();
        let path = self.root.path().trim_end_matches('/').to_owned();
        match self.host {
            "genshin.hoyoverse.com" => return self.genshin(),
            "fanfox.net" => {
                self.web.seed_domain(self.host, "isAdult", "1");
                if path.matches('/').count() > 2 {
                    target.set_path(&format!("{path}/1.html"));
                }
            }
            "readmng.com" if path.matches('/').count() > 1 => {
                target.set_path(&format!("{path}/all-pages"));
            }
            _ => (),
        }
        let page = self.fetch(target.as_str())?;
        let html = &page.body;
        match self.host {
            "mangakakalot.gg" => self.kakalot(html),
            "mangareader.to" => self.reader(html),
            "comic-walker.com" => self.walker(html),
            "wiemanga.com" | "mangatown.com" if !is_container(&page.url) => Err(Error::NotFound),
            "wiemanga.com" => self.wie(html),
            "fanfox.net" | "mangatown.com" | "mangahome.com" => self.numbered(html),
            "manga-tx.com" => self.tx(html),
            d if d.starts_with("union") => self.union(html, &page.url),
            "readallcomics.com"
            | "readcomicsonline.ru"
            | "readmng.com"
            | "zipcomic.com"
            | "newcomic.info" => self.comics(html),
            "hentaidude.com" => self.dude(page),
            "hentai.animestigma.com" => self.stigma(page),
            "hanime.tv" => self.hanime(html),
            "ilikecomix.com" => self.ilike(html, &page.url),
            _ => self.mangahost(html),
        }
    }
    fn fetch(&mut self, raw: &str) -> Result<Page, Error> {
        let url = parse_http_url(raw, Some(&self.root)).ok_or(Error::Protocol)?;
        let page = self.web.page(Method::Get, &url)?;
        let body = &page.body;
        match page.status {
            404 | 410 => Err(Error::NotFound),
            401 => Err(Error::AccountRequired),
            429 | 503 => Err(Error::RateLimited(None)),
            _ if rx!(r"g-recaptcha-response|cf-chl-|h-captcha|captcha required").is_match(body) => {
                Err(Error::CaptchaRequired)
            }
            _ if rx!(r"(?:login|sign in|account) required|please log in to (?:view|read)")
                .is_match(body) =>
            {
                Err(Error::AccountRequired)
            }
            403 if self.host.starts_with("mangahost") || self.host == "yesmangas.net" => {
                Err(Error::NotFound)
            }
            403 => Err(Error::Restricted),
            200..=299 => Ok(page),
            _ => Err(Error::Network),
        }
    }
    fn full(&self) -> bool {
        self.items.len() >= self.options.max_items
    }
    fn package(&mut self, name: &str) {
        self.title = Some(decode(name.trim())).filter(|s| !s.is_empty());
    }
    fn add(&mut self, raw: &str, name: Option<String>) {
        if !self.full()
            && let Some(url) = parse_http_url(raw, Some(&self.root))
            && self.seen.insert(url.clone())
        {
            self.items.push(
                Entry::new(url)
                    .with_name(name)
                    .with_package(self.title.clone())
                    .with_subdir(self.title.clone())
                    .with_referer(Some(self.referer.clone())),
            );
        }
    }
    fn links(&mut self, urls: Vec<&str>) {
        for url in urls {
            if self.full() {
                break;
            }
            self.add(url, None);
        }
    }
    fn images(&mut self, urls: &[&str], prefix: &str, fixed: Option<&str>) {
        let width = digits(urls.len());
        for (i, url) in urls.iter().enumerate() {
            if self.full() {
                break;
            }
            let ext = fixed.map_or_else(|| extension(url), |e| e);
            let name = (!prefix.is_empty()).then(|| format!("{prefix}{:0width$}.{ext}", i + 1));
            self.add(url, name);
        }
    }
}
