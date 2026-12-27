mod api;
mod forms;
mod helpers;
mod pages;
#[cfg(test)]
mod tests;

use crate::{
    crawl::{
        Entry, Error, Options, Output, extract_plaintext_urls, parse_http_url, referer_headers,
    },
    hostweb::{
        Api, CookieJar, Net, Scope, read_text, redirect,
        text::{Pattern, decode, first, rx, size},
    },
    providers::on_domain,
};
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use serde_json::Value;
use std::collections::HashSet;

pub const LOOPBACK_VAR: &str = "JD_DEC_PACK_03_ALLOW_LOOPBACK";
macro_rules! domains {
    ($( [$main:literal $(,$alias:literal)*] ),*) => {
        pub const ALL_DOMAINS: &[&str] = &[$($main, $($alias,)*)*];
        fn group(domain: &str) -> Option<&'static str> {
            match domain {
                $($main $(|$alias)* => Some($main),)*
                _ => None
            }
        }
    };
}
domains!(
    [
        "couchtuner.show",
        "couchtuner.cloud",
        "couchtuner.click",
        "couchtuner.host",
        "couchtuner.website",
        "couchtuner.top",
        "couchtuner.fun",
        "couchtuner.me",
        "couchtuner.network",
        "couchtuner.vip",
        "couchtuner.win",
        "watch-online.xyz",
        "watchseries-online.me",
        "2mycouchtuner.me",
        "mycouchtuner.li",
        "1couchtuner.club",
        "1couchtuner.me",
        "1couchtuner.xyz",
        "ecouchtuner.club",
        "ecouchtuner.me",
        "ecouchtuner.xyz",
        "icouchtuner.club",
        "icouchtuner.me",
        "icouchtuner.xyz"
    ],
    ["cum.st"],
    [
        "cuttty.com",
        "cuty.io",
        "cutty.app",
        "cety.app",
        "cuttlinks.com"
    ],
    ["datpiff.com"],
    ["deluxemusic.de", "deluxemusic.tv"],
    ["devideosrc.co"],
    [
        "dl-protect.cc",
        "dl-protect.net",
        "dl-protect.info",
        "dl-protect.link"
    ],
    ["downmagaz.net"],
    [
        "asianctv.site",
        "asianc.sh",
        "dramacool.pa",
        "dramacool.cr",
        "dramacool.ch",
        "dramacool.bz",
        "dramacool.video",
        "dramacool.movie",
        "dramacool.so",
        "dramacool.link",
        "dramacool.vc",
        "dramacool.fo",
        "asianctv.com",
        "asianctv.net"
    ],
    ["dramacool9.com.ro"],
    ["kisskh.com.ro"],
    ["dropden.com"],
    ["dropmeafile.com"],
    ["corenews.me"],
    ["crackhub.site"],
    ["cracked.com"],
    ["cript.to"],
    ["cybersansar.com", "cybersansar.com.np"],
    ["czechav.com"],
    ["degoo.com"],
    ["dlcrypt.net"],
    ["dancehallarena.com"],
    ["doci.pl"],
    ["douyin.com", "iesdouyin.com"]
);

fn route(u: &Url) -> Option<&'static str> {
    if matches!(u.scheme(), "jdlist" | "dlc" | "rsdf" | "ccf") {
        let data = u.as_str().split_once("://")?.1;
        return ((!data.is_empty() && u.scheme() == "jdlist")
            || data.split_once('/').is_some_and(|(_, v)| !v.is_empty()))
        .then_some("jdloader");
    }
    if !matches!(u.scheme(), "http" | "https")
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return None;
    }
    let h = u.host_str()?;
    let p = u.path();
    let full = &u[url::Position::BeforePath..];
    match h {
        "dummycnl.jdownloader.org" => {
            return rx!(r"^/#?[a-f0-9]+$")
                .is_match(full)
                .then_some("dummycnl.jdownloader.org");
        }
        "dummydirect.jdownloader.org" => {
            return rx!(r"^/[a-f0-9]+$")
                .is_match(full)
                .then_some("dummydirect.jdownloader.org");
        }
        _ => (),
    }
    let domain = ALL_DOMAINS.iter().copied().find(|d| on_domain(h, d))?;
    let prefix = h.strip_suffix(domain)?;
    let site = group(domain)?;
    let valid = matches_path(site, p, full, prefix, u.scheme());
    valid.then_some(site)
}
fn matches_path(site: &str, p: &str, full: &str, prefix: &str, scheme: &str) -> bool {
    let www = matches!(prefix, "" | "www.");
    match site {
        "corenews.me" => {
            prefix.is_empty() && scheme == "http" && rx!(r"^/[a-z0-9-]+/$").is_match(p)
        }
        "czechav.com" => prefix.is_empty() && rx!(r"^/members/gallery/[a-z0-9-]+/$").is_match(p),
        "degoo.com" => matches!(prefix, "cloud." | "app.") && rx!(r"^/share/[\w-]+$").is_match(p),
        "douyin.com" => prefix == "v." && rx!(r"^/[a-z0-9]+/?$").is_match(p),
        "dancehallarena.com" => {
            rx!(r"^(?:\w+\.)?$").is_match(prefix) && rx!(r"^/[a-z0-9/-]+$").is_match(p)
        }
        "downmagaz.net" => {
            rx!(r"^(?:[a-z0-9]+\.)?$").is_match(prefix)
                && (rx!(r"^/[\w-]+/\d+-[\w-]+\.html$").is_match(p)
                    || rx!(r"^/out\.php\?f=[a-z0-9]+&down=\d+$").is_match(full))
        }
        "asianctv.site" | "dramacool9.com.ro" | "kisskh.com.ro" => {
            rx!(r"^(?:www\d*\.)?$").is_match(prefix) && rx!(r"^/[\w-]+(?:\.html)?$").is_match(p)
        }
        _ if !www => false,
        "couchtuner.show" => rx!(r"^/\d{4}/\d{2}/[\w-]+/?$").is_match(p),
        "crackhub.site" => rx!(r"^/[a-z0-9-]+/?$").is_match(p),
        "cracked.com" => rx!(r"^/video_\d+_[a-z0-9-]+\.html$").is_match(p),
        "cript.to" => rx!(r"^/folder/[a-z0-9]+$").is_match(p),
        "cum.st" => rx!(r"^/creators/[^/]+/[\w:-]+.*").is_match(p),
        "cuttty.com" => rx!(r"^/[a-z0-9]+$").is_match(p),
        "cybersansar.com" => {
            rx!(r"^/(?:ev_)?thumbnail_view\.php\?gal_id=\d+$").is_match(full)
                || rx!(r"^/wallpaper_download\.php\?wid=\d+$").is_match(full)
                || rx!(r"^/video_download\.php\?vid=\d+$").is_match(full)
        }
        "datpiff.com" => rx!(r"^/[\w-]+-mixtape\.\d+\.html$").is_match(p),
        "deluxemusic.de" => p.len() > 1,
        "devideosrc.co" => rx!(r"^/(?:embed/download|movie)/tt\d+$").is_match(p),
        "dl-protect.cc" => rx!(r"^/[a-z0-9]+\?.*$").is_match(full),
        "dlcrypt.net" => rx!(r"^/(gets|views)/[a-z0-9]+$").is_match(p),
        "doci.pl" => rx!(r"^/[^?&]+$").is_match(full),
        "dropden.com" => rx!(r"^/[a-z0-9]{10,}$").is_match(p),
        "dropmeafile.com" => rx!(r"^/#[a-z0-9]+$").is_match(full),
        _ => false,
    }
}

#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    route(url)
}
#[must_use]
pub fn is_container(url: &Url) -> bool {
    route(url).is_some()
}
#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    let site = route(url)?;
    let mut u = url.clone();
    if site == "jdloader" {
        return Some(u);
    }
    if site != "corenews.me" {
        u.set_scheme("https").ok()?;
    }
    let h = url.host_str()?;
    for dead in [
        "dramacool.link",
        "asianc.sh",
        "dl-protect.info",
        "dl-protect.net",
        "cybersansar.com.np",
    ] {
        if on_domain(h, dead) {
            u.set_host(Some(&h.replace(dead, site))).ok()?;
        }
    }
    if site == "devideosrc.co" {
        u.set_host(Some(site)).ok()?;
        u.set_path(&format!("/embed/download/{}", leaf(url)));
    }
    Some(u)
}
#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    let u = canonical(url)?;
    if site_host(&u)? == "jdloader" {
        return Some(u.into());
    }
    Some(format!(
        "{}://{}",
        u.host_str()?,
        u[url::Position::BeforePath..].trim_start_matches('/')
    ))
}
fn leaf(u: &Url) -> &str {
    u.path().rsplit('/').next().map_or("", |s| s)
}
fn absolute(s: &str) -> Result<Url, Error> {
    parse_http_url(s, None).ok_or(Error::Protocol)
}
fn allowed(h: &str) -> bool {
    ALL_DOMAINS.iter().any(|d| on_domain(h, d)) || h == "support2.lsdsoftware.com"
}

pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output, Error> {
    let net = Net::new(Scope {
        label: "dec_pack_03",
        loopback_var: LOOPBACK_VAR,
        media: allowed,
        plain_media: true,
    })?;
    run(url, options, cancel, &net)
}

struct Web<'a> {
    api: &'a dyn Api,
    cancel: &'a CancelToken,
    cookies: CookieJar,
    options: &'a Options,
    items: Vec<Entry>,
    package: Option<String>,
    seen: HashSet<Url>,
}
struct Page {
    url: Url,
    html: String,
    location: Option<Url>,
}

fn run(url: &Url, options: &Options, cancel: &CancelToken, api: &dyn Api) -> Result<Output, Error> {
    let site = route(url).ok_or(Error::InvalidUrl)?;
    let u = canonical(url).ok_or(Error::InvalidUrl)?;
    let mut web = Web {
        api,
        cancel,
        cookies: CookieJar::default(),
        options,
        items: Vec::new(),
        package: None,
        seen: HashSet::new(),
    };
    web.check()?;
    if options.max_items == 0 || options.max_pages == 0 {
        return Err(Error::Empty);
    }
    let result = match site {
        "jdloader" | "dummycnl.jdownloader.org" | "dummydirect.jdownloader.org" => {
            helpers::local(&mut web, &u, site)
        }
        "czechav.com" => Err(Error::AccountRequired),
        "degoo.com" => api::degoo(&mut web, &u),
        "cum.st" => api::creator(&mut web, &u),
        "dropden.com" => api::dropden(&mut web, &u),
        "dropmeafile.com" => api::dropme(&mut web, &u),
        "cuttty.com" | "cript.to" | "dlcrypt.net" | "dl-protect.cc" => {
            forms::resolve(&mut web, &u, site)
        }
        _ => pages::crawl(&mut web, &u, site),
    };
    web.check()?;
    if web.items.is_empty() {
        result?;
        return Err(Error::Empty);
    }
    Ok(Output::finish(web.package, web.items, options.max_items).with_partial(result.err()))
}

impl Web<'_> {
    fn full(&self) -> bool {
        self.items.len() >= self.options.max_items
    }
    fn check(&self) -> Result<(), Error> {
        if self.cancel.is_cancelled() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
    fn add(&mut self, mut e: Entry) {
        if !self.full()
            && matches!(e.url.scheme(), "http" | "https")
            && e.url.username().is_empty()
            && e.url.password().is_none()
            && self.seen.insert(e.url.clone())
        {
            if e.package.is_none() {
                e = e.with_package(self.package.clone());
            }
            self.items.push(e);
        }
    }
    fn link(&mut self, s: &str, base: &Url) {
        if let Some(u) = parse_http_url(s, Some(base)) {
            self.add(Entry::new(u));
        }
    }
    fn get(&mut self, u: &Url) -> Result<Page, Error> {
        self.request(u, None, HeaderMap::new(), true)
    }
    fn request(
        &mut self,
        start: &Url,
        mut body: Option<String>,
        mut headers: HeaderMap,
        follow: bool,
    ) -> Result<Page, Error> {
        let mut url = start.clone();
        for _ in 0..=5 {
            self.check()?;
            if !url.host_str().is_some_and(allowed)
                || url.port().is_some()
                || !url.username().is_empty()
                || url.password().is_some()
                || !(url.scheme() == "https"
                    || url.host_str() == Some("corenews.me") && url.scheme() == "http")
            {
                return Err(Error::Restricted);
            }
            let cookie = self.cookies.header_for(&url);
            let response = match body.as_ref() {
                Some(data) => self.api.post(&url, &headers, data.clone(), cookie),
                None => self.api.get(&url, &headers, cookie),
            }
            .map_err(|_| Error::Network)?;
            self.cookies.absorb(&url, response.headers());
            if let Some(wait) = crate::retry::response_delay(&response) {
                return Err(Error::RateLimited(Some(std::time::Duration::from_secs(
                    wait,
                ))));
            }
            let status = response.status();
            let location = redirect(status, response.headers(), &url).transpose()?;
            if follow && let Some(next) = &location {
                if next.origin() != url.origin() {
                    return Err(Error::Restricted);
                }
                if !matches!(status.as_u16(), 307 | 308) {
                    body = None;
                    headers.remove(header::CONTENT_TYPE);
                }
                url = next.clone();
                continue;
            }
            match status.as_u16() {
                400 | 404 | 410 => return Err(Error::NotFound),
                401 => return Err(Error::PasswordRequired),
                403 if url
                    .host_str()
                    .and_then(|h| ALL_DOMAINS.iter().find(|d| on_domain(h, d)))
                    .and_then(|d| group(d))
                    == Some("asianctv.site") =>
                {
                    return Err(Error::NotFound);
                }
                403 => return Err(Error::Restricted),
                429 => return Err(Error::RateLimited(None)),
                500.. => return Err(Error::Network),
                _ => (),
            }
            return Ok(Page {
                url,
                location,
                html: read_text(response)?,
            });
        }
        Err(Error::Protocol)
    }
}
