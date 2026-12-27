use crate::{
    crawl::{Entry, Error, Options, Output, parse_http_url},
    hostweb::{
        Api, Method, Net, Page, Scope, Session, read_text, redirect,
        text::{decode, first, rx, url_name},
    },
    providers::on_domain,
};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use routes::allowed;
use serde_json::Value;
use std::collections::HashSet;

mod documents;
mod routes;
mod social;
#[cfg(test)]
mod tests;
pub use routes::{ALL_DOMAINS, canonical, is_container, link_id, site_host};

pub const LOOPBACK_VAR: &str = "JD_DEC_SOCIAL_DOCS_ALLOW_LOOPBACK";

pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output, Error> {
    let net = Net::new(Scope {
        label: "social and documents",
        loopback_var: LOOPBACK_VAR,
        media: allowed,
        plain_media: false,
    })?;
    run(url, options, cancel, &net)
}

fn run(url: &Url, options: &Options, cancel: &CancelToken, api: &dyn Api) -> Result<Output, Error> {
    let site = site_host(url).ok_or(Error::InvalidUrl)?;
    let source = canonical(url).ok_or(Error::InvalidUrl)?;
    let mut state = State {
        session: Session::new(api, Some(cancel), allowed),
        options,
        items: Vec::new(),
        seen: HashSet::new(),
        pages: HashSet::new(),
        package: None,
    };
    state.session.check()?;
    if !state.more() {
        return Err(Error::Empty);
    }
    let result = match site {
        "t.co" | "pin.it" | "tmblr.co" | "fb.watch" | "vk.cc" => state.short(&source, site),
        "issuu.com" => documents::issuu(&mut state, &source),
        "photos.google.com" | "photos.app.goo.gl" => documents::photos(&mut state, &source),
        "slideshare.net" | "scribd.com" => documents::listing(&mut state, source, site),
        _ => social::crawl(&mut state, &source, site),
    };
    state.session.check()?;
    if state.items.is_empty() {
        result?;
        return Err(Error::Empty);
    }
    Ok(Output::finish(state.package, state.items, options.max_items).with_partial(result.err()))
}

struct State<'a> {
    session: Session<'a, dyn Api + 'a>,
    options: &'a Options,
    items: Vec<Entry>,
    seen: HashSet<Url>,
    pages: HashSet<Url>,
    package: Option<String>,
}

impl State<'_> {
    fn more(&self) -> bool {
        self.items.len() < self.options.max_items && self.pages.len() < self.options.max_pages
    }

    fn add(&mut self, url: Url, name: Option<String>, subdir: Option<String>) {
        if self.items.len() >= self.options.max_items || !self.seen.insert(url.clone()) {
            return;
        }
        let name = name.or_else(|| url_name(url.path_segments()?.next_back()?));
        self.items.push(
            Entry::new(url)
                .with_name(name)
                .with_subdir(subdir)
                .with_package(self.package.clone()),
        );
    }

    fn get(&mut self, url: &Url) -> Result<Page, Error> {
        if !self.more() || !self.pages.insert(url.clone()) {
            return Err(Error::Empty);
        }
        let page = self.session.page(Method::Get, url)?;
        check(page.status, &page.url, &page.body)?;
        Ok(page)
    }

    fn short(&mut self, url: &Url, site: &str) -> Result<(), Error> {
        let mut current = url.clone();
        while self.more() && self.pages.insert(current.clone()) {
            self.session.check()?;
            let response = self
                .session
                .api
                .get(&current, &http::HeaderMap::new(), None)
                .map_err(|_| Error::Network)?;
            if let Some(delay) = crate::retry::response_delay(&response) {
                return Err(Error::RateLimited(Some(std::time::Duration::from_secs(
                    delay,
                ))));
            }
            let status = response.status();
            let mut dest = if let Some(loc) = redirect(status, response.headers(), &current) {
                loc?
            } else {
                let body = read_text(response)?;
                check(status.as_u16(), &current, &body)?;
                if site != "t.co" {
                    return Err(Error::NotFound);
                }
                first(
                    rx!(r#"http-equiv=["']refresh["']\s+content=["']\d+;\s*url=([^"']+)"#),
                    &body,
                )
                .and_then(|s| parse_http_url(s.trim_end_matches("#_=_"), None))
                .ok_or(Error::NotFound)?
            };
            if site == "vk.cc"
                && dest.host_str().is_some_and(|h| {
                    on_domain(h, "vk.com") || on_domain(h, "vk.ru") || on_domain(h, "vk.cc")
                })
            {
                if let Some(raw) = query(&dest, "to") {
                    dest = parse_http_url(&raw, None).ok_or(Error::Protocol)?;
                } else if dest.scheme() == "https"
                    && dest.port().is_none()
                    && dest.username().is_empty()
                    && dest.password().is_none()
                    && (dest.path() == "/away.php" || site_host(&dest) == Some(site))
                {
                    current = dest;
                    continue;
                }
            }
            if dest == current || site_host(&dest) == Some(site) {
                return Err(Error::NotFound);
            }
            let clean = parse_http_url(dest.as_str(), None).ok_or(Error::Protocol)?;
            self.add(clean, None, None);
            return Ok(());
        }
        Err(Error::NotFound)
    }
}

fn check(status: u16, url: &Url, body: &str) -> Result<(), Error> {
    if crate::providers::detection::detect_html_challenge(status,None,None,body).is_some() || rx!(
        r#"captcha_required|g-recaptcha-response|hcaptcha-response|<title>captcha|/captcha/verify"#
    )
    .is_match(body)
    {
        return Err(Error::CaptchaRequired);
    }
    if status == 429
        || rx!(r#"rate limit exceeded|too many requests|please wait a few minutes"#).is_match(body)
    {
        return Err(Error::RateLimited(None));
    }
    if matches!(status, 404 | 410)
        || rx!(r#"album is empty<|document does not exist|page isn't available|tweetnotfound"#)
            .is_match(body)
    {
        return Err(Error::NotFound);
    }
    if status == 401
        || rx!(r"^/(accounts/)?(login|signin)(/|$)").is_match(url.path())
        || rx!(r#"login_required|login required|log in to (?:continue|view)|sign in to (?:view|continue)|"requires_login"\s*:\s*true"#).is_match(body)
    {
        return Err(Error::AccountRequired);
    }
    if matches!(status, 403 | 451)
        || rx!(r#"access denied|this account is private|private album|"is_private"\s*:\s*true"#)
            .is_match(body)
    {
        return Err(Error::Restricted);
    }
    if !(200..300).contains(&status) {
        return Err(Error::Protocol);
    }
    Ok(())
}

fn query(url: &Url, key: &str) -> Option<String> {
    url.query_pairs()
        .find(|(k, v)| k == key && !v.is_empty())
        .map(|(_, v)| v.into_owned())
}

fn parse(raw: &str) -> Result<Url, Error> {
    Url::parse(raw).map_err(|_| Error::InvalidUrl)
}

fn title(body: &str) -> Option<String> {
    first(
        rx!(r#"<meta[^>]+property=["']og:title["'][^>]+content=["']([^"']+)"#),
        body,
    )
    .or_else(|| first(rx!(r"<title[^>]*>([^<]+)</title>"), body))
    .map(|s| decode(s.trim()))
}

fn json(page: &Page) -> Result<Value, Error> {
    serde_json::from_str(&page.body).map_err(|_| Error::Protocol)
}
