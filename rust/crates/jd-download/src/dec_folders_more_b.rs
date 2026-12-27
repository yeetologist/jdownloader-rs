mod api;
mod html;
mod listings;
#[cfg(test)]
mod tests;

use crate::{
    crawl::{Entry, Error, Options, Output, extract_href_urls, parse_http_url},
    hostweb::{
        Api, Method, Net, Page, Scope, Session,
        text::{decode, first, rx, size, url_name},
    },
    providers::on_domain,
};
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use serde_json::Value;
use std::collections::HashSet;

pub const LOOPBACK_VAR: &str = "JD_DEC_FOLDERS_MORE_B_ALLOW_LOOPBACK";

macro_rules! domains {
    ($( $main:literal $(| $alias:literal)* ),+ $(,)?) => {
        pub const ALL_DOMAINS: &[&str] = &[$($main, $($alias,)*)+];
        fn primary(host: &str) -> Option<&'static str> {
            match host {
                $($main $(| $alias)* => Some($main),)+
                _ => None,
            }
        }
    };
}
domains! {
    "mocha.my", "myrient.erista.me", "123pan.com", "picdrop.com", "premiumize.me", "zevera.com",
    "pornhost.com", "qiwi.gg" | "spyderrock.com", "rootz.so", "saikoanimes.net",
    "simfileshare.net" | "simfil.es", "solidfiles.com", "swiftuploads.com", "uploadzap.com",
    "akirabox.com" | "akirabox.to", "filearn.top", "up4share.org", "thisvid.com", "u.115.com" | "115.com",
    "ufile.io" | "uploadfiles.io", "uloz.to" | "ulozto.sk" | "ulozto.cz" | "ulozto.net" | "zachowajto.pl",
    "upfiles.com" | "upfiles.app" | "upfiles.io" | "upfiles.download" | "upfilesurls.com" | "nexnoo.com" | "upfion.com" | "upfilesgo.com",
    "uploader.jp" | "getuploader.com", "uploadg.com", "upstore.net" | "upsto.re", "workupload.com", "wrzuta.net", "xup.in",
}

fn family(host: &str) -> Option<&'static str> {
    if rx!(r"^u[a-z0-9]\.getuploader\.com$").is_match(host) {
        return Some("uploader.jp");
    }
    if rx!(r"^\w+\.(?:ufile|uploadfiles)\.io$").is_match(host) {
        return Some("ufile.io");
    }
    for d in ["premiumize.me", "zevera.com", "xup.in"] {
        if on_domain(host, d) {
            return Some(d);
        }
    }
    let site = primary(host.strip_prefix("www.").unwrap_or(host))?;
    match site {
        "uploader.jp" => None,
        "myrient.erista.me" if host != site => None,
        _ => Some(site),
    }
}
fn matches_path(u: &Url, site: &str) -> bool {
    let path = u.path();
    let pattern = match site {
        "mocha.my" => rx!(r"^/share/[a-z0-9_-]+$"),
        "myrient.erista.me" => rx!(r"^/files/.+$"),
        "123pan.com" => {
            return rx!(r"^/s/[a-z0-9_-]+$").is_match(path)
                && u.fragment()
                    .is_none_or(|f| rx!(r"^folderID=[0-9]+$").is_match(f));
        }
        "picdrop.com" => {
            return u.query().is_none()
                && u.fragment().is_none()
                && rx!(r"^/[\w-]+/[a-z0-9]+$").is_match(path);
        }
        "premiumize.me" | "zevera.com" => {
            return path == "/files"
                && u.query()
                    .is_none_or(|q| rx!(r"^folder_id=[a-z0-9_-]+$").is_match(q));
        }
        "pornhost.com" => rx!(r"^/(?:[0-9]+.*|embed/[0-9]+)$"),
        "qiwi.gg" => rx!(r"^/folder/[a-f0-9]{24}$"),
        "rootz.so" => rx!(r"^/folder/[a-z0-9]+$"),
        "saikoanimes.net" => {
            return rx!(r"^/baixarr/(?:folderr/)?$").is_match(path)
                && u.query()
                    .is_some_and(|q| rx!(r"^(?:id)?=[a-z0-9:]+$").is_match(q));
        }
        "simfileshare.net" => rx!(r"^/folder/[0-9]+/?$"),
        "solidfiles.com" => rx!(r"^/(?:folder|v)/[a-z0-9]+/?$"),
        "swiftuploads.com" | "uploadzap.com" | "akirabox.com" | "filearn.top" | "up4share.org" => {
            rx!(r"^/[a-z0-9]+/folder$")
        }
        "thisvid.com" => {
            return !rx!(r"^/albums/most-popular").is_match(path)
                && rx!(r"^/(?:albums/[a-z0-9-]+/|playlist/[0-9]+/videos?/[^/]+/?)$")
                    .is_match(path);
        }
        "u.115.com" => rx!(r"^/folder/[a-z0-9]{1,11}$"),
        "ufile.io" | "upfiles.com" => rx!(r"^/f/[a-z0-9]+$"),
        "uloz.to" => rx!(r"^/(?:(?:download|file)-tracking/[a-f0-9]{96}|folder/[a-z0-9]+.*)$"),
        "uploader.jp" => rx!(r"^/.+$"),
        "uploadg.com" => rx!(r"^/drive/s/[a-z0-9]{30}$"),
        "upstore.net" => rx!(r"^/d/[a-z0-9]+$"),
        "workupload.com" => rx!(r"^/archive/[a-z0-9]+$"),
        "wrzuta.net" => rx!(r"^/folder/[a-z0-9]{12}/?$"),
        "xup.in" => rx!(r"^/a,[0-9]+(?:/.+)?$"),
        _ => return false,
    };
    pattern.is_match(path)
}

#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some_and(|f| f.starts_with("jd-file="))
    {
        return None;
    }
    let site = family(url.host_str()?)?;
    matches_path(url, site).then_some(site)
}
#[must_use]
pub fn is_container(url: &Url) -> bool {
    site_host(url).is_some()
}
#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    let site = site_host(url)?;
    let mut out = url.clone();
    out.set_scheme("https").ok()?;
    if site != "123pan.com" {
        out.set_fragment(None);
    }
    if site == "u.115.com" {
        out.set_host(Some("115.com")).ok()?;
    }
    Some(out)
}
#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    let mut out = canonical(url)?;
    if !matches!(
        site_host(url)?,
        "premiumize.me" | "zevera.com" | "saikoanimes.net" | "uploader.jp"
    ) {
        out.set_query(None);
    }
    Some(out.into())
}
type Web<'a> = Session<'a, dyn Api + 'a>;
struct Folder<'a> {
    url: Url,
    site: &'static str,
    options: &'a Options,
    package: Option<String>,
    items: Vec<Entry>,
    seen: HashSet<Url>,
}
fn endpoint(raw: &str) -> Result<Url, Error> {
    parse_http_url(raw, None).ok_or(Error::Protocol)
}
fn checked(p: Page) -> Result<Page, Error> {
    let challenge = rx!(
        r#"fa fa-shield-check|class=["'](?:g-recaptcha|h-captcha|cf-turnstile)["']|<title>Just a moment"#
    );
    match p.status {
        404 | 410 => Err(Error::NotFound),
        429 => Err(Error::RateLimited(None)),
        _ if challenge.is_match(&p.body) => Err(Error::CaptchaRequired),
        401 => Err(Error::AccountRequired),
        403 => Err(Error::Restricted),
        503 => Err(Error::RateLimited(None)),
        200..=299 => Ok(p),
        _ => Err(Error::Protocol),
    }
}
fn get(web: &mut Web<'_>, url: &Url) -> Result<Page, Error> {
    checked(web.page(Method::Get, url)?)
}
impl Folder<'_> {
    fn id(&self) -> &str {
        self.url
            .path()
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or_default()
    }
    fn full(&self) -> bool {
        self.items.len() >= self.options.max_items
    }
    fn add(&mut self, entry: Entry) {
        if !self.full() && self.seen.insert(entry.url.clone()) {
            let package = entry.package.clone().or_else(|| self.package.clone());
            self.items.push(entry.with_package(package));
        }
    }
    fn password(&self) -> Result<&str, Error> {
        self.options
            .password
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or(Error::PasswordRequired)
    }
    fn run(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        match self.site {
            "premiumize.me" | "zevera.com" => Err(Error::AccountRequired),
            "mocha.my" => self.mocha(web),
            "123pan.com" => self.pan(web),
            "picdrop.com" => self.picdrop(web),
            "rootz.so" => self.rootz(web),
            "u.115.com" => self.u115(web),
            "uloz.to" => self.uloz(web),
            "uploadg.com" => self.uploadg(web),
            _ => self.html(web),
        }
    }
}
fn allowed(h: &str) -> bool {
    family(h).is_some() || matches!(h, "api.mocha.my" | "apis.uloz.to" | "web.api.115.com")
}
fn scope(site: &str) -> fn(&str) -> bool {
    match site {
        "mocha.my" => |h| h == "api.mocha.my",
        "123pan.com" => |h| family(h) == Some("123pan.com"),
        "uloz.to" => |h| h == "apis.uloz.to",
        "u.115.com" => |h| matches!(h, "115.com" | "www.115.com" | "web.api.115.com"),
        "uploadg.com" => |h| family(h) == Some("uploadg.com"),
        "workupload.com" => |h| family(h) == Some("workupload.com"),
        "uploader.jp" => |h| family(h) == Some("uploader.jp"),
        _ => allowed,
    }
}
fn execute(
    url: &Url,
    options: &Options,
    cancel: &CancelToken,
    api: &dyn Api,
) -> Result<Output, Error> {
    let site = site_host(url).ok_or(Error::InvalidUrl)?;
    let mut web = Session::new(api, Some(cancel), scope(site));
    web.check()?;
    if options.max_items == 0 || options.max_pages == 0 {
        return Err(Error::Empty);
    }
    let mut folder = Folder {
        url: canonical(url).ok_or(Error::InvalidUrl)?,
        site,
        options,
        package: None,
        items: vec![],
        seen: HashSet::new(),
    };
    let result = folder.run(&mut web);
    web.check()?;
    if folder.items.is_empty() {
        result?;
        return Err(Error::Empty);
    }
    Ok(Output::finish(folder.package, folder.items, options.max_items).with_partial(result.err()))
}
pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output, Error> {
    let net = Net::new(Scope {
        label: "folder or album",
        loopback_var: LOOPBACK_VAR,
        media: allowed,
        plain_media: false,
    })?;
    execute(url, options, cancel, &net)
}
