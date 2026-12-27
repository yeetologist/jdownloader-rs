mod api;
mod domains;
mod links;
mod listing;
mod media;
#[cfg(test)]
mod tests;

use crate::{
    crawl::{Entry, Error, Options, Output, parse_http_url},
    hostweb::{
        Api, Method, Net, Page, Scope, Session, redirect,
        text::{decode, first, rx},
    },
    providers::on_domain,
};
pub use domains::ALL_DOMAINS;
use http::{HeaderMap, HeaderValue};
use jd_form::cancel::CancelToken;
pub use links::{canonical, is_container, link_id, site_host};
use reqwest::Url;
use std::collections::HashSet;
pub const LOOPBACK_VAR: &str = "JD_DEC_VIDEO_PROFILES_ALLOW_LOOPBACK";

pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output, Error> {
    let net = Net::new(Scope {
        label: "Video profiles",
        loopback_var: LOOPBACK_VAR,
        media: links::allowed,
        plain_media: false,
    })?;
    run(&net, url, options, cancel)
}

struct Crawler<'a> {
    web: Session<'a, dyn Api + 'a>,
    host: &'static str,
    root: Url,
    package: Option<String>,
    subdir: Option<String>,
    items: Vec<Entry>,
    seen: HashSet<Url>,
    remaining: usize,
    limit: usize,
}

fn run(api: &dyn Api, url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output, Error> {
    let host = site_host(url).ok_or(Error::InvalidUrl)?;
    let pages: fn(&str) -> bool = if host == "spankbang.com" {
        |h| on_domain(h, "spankbang.com") || on_domain(h, "spankbang.party")
    } else {
        links::allowed
    };
    let mut c = Crawler {
        web: Session::new(api, Some(cancel), pages),
        host,
        root: canonical(url).ok_or(Error::InvalidUrl)?,
        package: None,
        subdir: None,
        items: vec![],
        seen: HashSet::new(),
        remaining: options.max_pages,
        limit: options.max_items,
    };
    c.web.check()?;
    if c.done() {
        return Err(Error::Empty);
    }
    let result = c.start();
    c.web.check()?;
    if c.items.is_empty() {
        return Err(result.err().unwrap_or(Error::Empty));
    }
    Ok(Output::finish(c.package, c.items, c.limit).with_partial(result.err()))
}

fn leaf(url: &Url) -> &str {
    url.path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
}
fn join(base: &Url, path: &str) -> Result<Url, Error> {
    parse_http_url(path, Some(base)).ok_or(Error::Protocol)
}

impl Crawler<'_> {
    fn start(&mut self) -> Result<(), Error> {
        let root = self.root.clone();
        let p = root.path();
        match self.host {
            "xh.video" => self.short(),
            "xhamster.com" if p.starts_with("/my/") => Err(Error::AccountRequired),
            "xvideos.com" if !p.starts_with("/favorite/") => self.xvideos(),
            "manyvids.com" => self.manyvids(),
            "pornbox.com" => self.pornbox(),
            "motherless.xxx" if rx!(r"^/(?:g/[^/]+|G[a-f0-9]+)/[a-f0-9]+/?$").is_match(p) => {
                self.add(&format!("/{}", leaf(&root)), None);
                Ok(())
            }
            "pornhub.com" if p.ends_with("/gifs") => {
                for suffix in ["public", "video"] {
                    self.add(&format!("{p}/{suffix}"), None);
                }
                Ok(())
            }
            _ => self.listing(root),
        }
    }

    fn done(&self) -> bool {
        self.remaining == 0 || self.items.len() >= self.limit
    }
    fn fetch(&mut self, url: &Url, method: Method) -> Result<Page, Error> {
        self.fetch_with(url, method, HeaderMap::new())
    }
    fn fetch_with(
        &mut self,
        url: &Url,
        method: Method,
        mut headers: HeaderMap,
    ) -> Result<Page, Error> {
        self.remaining = self.remaining.checked_sub(1).ok_or(Error::Empty)?;
        if matches!(method, Method::Post(_))
            || url.query().is_some_and(|q| q.contains("mode=async"))
        {
            headers.insert(
                "x-requested-with",
                HeaderValue::from_static("XMLHttpRequest"),
            );
        }
        let page = self.web.page_with_headers(method, url, &headers)?;
        if self.host == "manyvids.com" && page.url.path() == "/enter" {
            return Err(Error::Restricted);
        }
        classify(page.status, &page.body)?;
        Ok(page)
    }
    fn short(&mut self) -> Result<(), Error> {
        let res = self
            .web
            .api
            .get(&self.root, &HeaderMap::new(), None)
            .map_err(|_| Error::Network)?;
        if let Some(delay) = crate::retry::response_delay(&res) {
            return Err(Error::from(crate::hostweb::Fault::Delayed(delay)));
        }
        let Some(target) = redirect(res.status(), res.headers(), &self.root) else {
            classify(res.status().as_u16(), "")?;
            return Err(Error::NotFound);
        };
        self.add(target?.as_str(), None);
        Ok(())
    }
    fn add(&mut self, raw: &str, name: Option<String>) {
        if self.items.len() >= self.limit {
            return;
        }
        let base = self.web.last_url().unwrap_or(&self.root);
        if let Some(url) = parse_http_url(raw, Some(base))
            && self.seen.insert(url.clone())
        {
            self.items.push(
                Entry::new(url)
                    .with_name(name)
                    .with_package(self.package.clone())
                    .with_subdir(self.subdir.clone())
                    .with_referer(Some(self.root.clone())),
            );
        }
    }
}

fn classify(status: u16, body: &str) -> Result<(), Error> {
    let offline = rx!(concat!(
        "the photo is currently pending review|this (?:video|gallery|album) ",
        "(?:has been (?:deleted|removed)|does not exist)|video not found|",
        "play-error|error-sorry|remove-video|video_removed_page|",
        "this video is (no longer available|under review)"
    ));
    if matches!(status, 404 | 410) || offline.is_match(body) {
        return Err(Error::NotFound);
    }
    if status == 429 || rx!("too many requests|rate limit exceeded").is_match(body) {
        return Err(Error::RateLimited(None));
    }
    let captcha = rx!(
        r#"g-recaptcha-response|class=["'](?:g-recaptcha|h-captcha)|captcha required|verify you are human"#
    );
    if captcha.is_match(body) {
        return Err(Error::CaptchaRequired);
    }
    if rx!("this gallery (needs|requires) password|password required").is_match(body) {
        return Err(Error::PasswordRequired);
    }
    let account = rx!(concat!(
        "profile/private-lock|this profile is visible to friends only|this gallery is visible for|",
        "this (album|video|playlist|gallery) is (a )?private|login required|",
        "please (log in|sign in) to (view|watch)|title-hide-user"
    ));
    if status == 401 || account.is_match(body) {
        return Err(Error::AccountRequired);
    }
    if rx!(
        "agegate-title|Altersverifizierung|Eporner Age Verification|not available in your country"
    )
    .is_match(body)
    {
        return Err(Error::Restricted);
    }
    match status {
        200..=299 => Ok(()),
        403 | 451 => Err(Error::Restricted),
        _ => Err(Error::Network),
    }
}
