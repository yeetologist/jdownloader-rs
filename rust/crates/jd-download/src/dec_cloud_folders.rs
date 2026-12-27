use crate::{
    crawl::{Entry, Error, Options, Output, parse_http_url},
    hostweb::{
        Api, Method, Net, Page, Scope, Session,
        text::{decode, first, rx},
    },
    providers::on_domain,
};
use http::{HeaderMap, HeaderValue};
use jd_form::cancel::CancelToken;
use serde_json::Value;
use url::Url;

mod aes;
mod dav;
mod listings;
mod mega;
mod pages;
#[cfg(test)]
mod tests;

pub const LOOPBACK_VAR: &str = "JD_DEC_CLOUD_FOLDERS_ALLOW_LOOPBACK";
macro_rules! sites {
    ($($primary:literal $(| $alias:literal)*),+ $(,)?) => {
        pub const ALL_DOMAINS:&[&str]=&[$($primary,$($alias,)*)+];
        fn family(host:&str)->Option<&'static str>{
            $(if on_domain(host,$primary) $(|| on_domain(host,$alias))* { return Some($primary); })+
            None
        }
        fn redirects(site: &str) -> fn(&str) -> bool {
            match site {
                $($primary => |host| family(host) == Some($primary)
                    || ($primary == "onedrive.live.com" && host == "api.onedrive.com"),)+
                _ => |_| false,
            }
        }
    }
}
sites!(
    "mega.nz" | "mega.co.nz" | "mega.enc",
    "dropbox.com" | "db.tt" | "dl.dropboxusercontent.com",
    "onedrive.live.com" | "skydrive.live.com" | "1drv.ms" | "sdrv.ms",
    "box.com" | "box.net",
    "disk.yandex.net"
        | "yandex.net"
        | "yandex.com"
        | "yandex.com.tr"
        | "yandex.ru"
        | "yandex.ua"
        | "yadi.sk"
        | "yadisk.cc"
        | "yandex.kz",
    "cloud.mail.ru",
    "pcloud.com" | "pcloud.link" | "pc.cd",
    "icedrive.net",
    "terabox.com"
        | "teraearn.com"
        | "1024tera.com"
        | "teraboxapp.com"
        | "dubox.com"
        | "4funbox.com"
        | "mirrobox.com"
        | "1024terabox.com"
        | "terabox.app"
        | "gibibox.com"
        | "goaibox.com"
        | "terabox.fun"
        | "terastream.fun",
    "allsync.com",
    "stackstorage.com"
);

fn param(u: &Url, key: &str) -> Option<String> {
    u.query_pairs()
        .chain(url::form_urlencoded::parse(
            u.fragment().unwrap_or_default().as_bytes(),
        ))
        .filter(|(k, v)| k.eq_ignore_ascii_case(key) && !v.is_empty())
        .last()
        .map(|(_, v)| v.into_owned())
}
fn unescape(s: &str) -> String {
    percent_encoding::percent_decode_str(s)
        .decode_utf8_lossy()
        .into_owned()
}
#[must_use]
pub fn site_host(u: &Url) -> Option<&'static str> {
    if !u.username().is_empty() || u.password().is_some() || u.port().is_some() {
        return None;
    }
    if matches!(u.scheme(), "mega" | "chrome") {
        return mega::matches(u).then_some("mega.nz");
    }
    if !matches!(u.scheme(), "https" | "http") {
        return None;
    }
    let host = u.host_str()?;
    let site = family(host)?;
    let p = u.path();
    let valid = match site {
        "mega.nz" => host != "mega.enc" && mega::matches(u),
        "dropbox.com" => match host {
            "db.tt" | "www.db.tt" => rx!(r"^/[A-Za-z0-9]+$").is_match(p),
            "dl.dropboxusercontent.com" => p.starts_with("/s/") && p.len() > 3,
            "www.dropbox.com" | "dropbox.com" => rx!(r"^/(sh|s|sc|scl|l)/.+").is_match(p),
            _ => false,
        },
        "onedrive.live.com" => {
            p.len() > 1 || param(u, "id").or_else(|| param(u, "resid")).is_some()
        }
        "box.com" => {
            rx!(r"^/s(?:hared)?/(?:[a-z0-9]{32}|[a-z0-9]{20})(?:/(?:file|folder)/\d+)?/?$")
                .is_match(p)
        }
        "disk.yandex.net" => {
            rx!(r"^/(?:d|i)/[\w-]+").is_match(p)
                || (matches!(
                    p.trim_end_matches('/'),
                    "/public" | "/disk/public" | "/mail"
                ) && (param(u, "hash").is_some() || u.fragment().is_some()))
                || param(u, "url").is_some_and(|s| s.starts_with("ya-disk-public://"))
        }
        "cloud.mail.ru" => {
            rx!(r"^/(?:public/[A-Za-z0-9]+/.+|(?:files/)?[A-Z0-9]{32})$").is_match(&unescape(p))
        }
        "pcloud.com" if on_domain(host, "pc.cd") => rx!(r"^/[A-Za-z0-9]+$").is_match(p),
        "pcloud.com" => {
            (p == "/publink/show" || param(u, "page").as_deref() == Some("publink"))
                && param(u, "code").is_some()
        }
        "icedrive.net" => rx!(r"^/(0|s)/[A-Za-z0-9]+$").is_match(p),
        "terabox.com" if on_domain(host, "terabox.fun") || on_domain(host, "terastream.fun") => {
            rx!(r"^/sl/[A-Za-z0-9]{8,}$").is_match(p)
        }
        "terabox.com" => {
            rx!(r"^/s/[A-Za-z0-9_-]+$").is_match(p)
                || p.contains("/sharing/")
                || (rx!(r"/(init|link|filelist|videoPlay)$").is_match(p)
                    && param(u, "surl").is_some())
        }
        "stackstorage.com" | "allsync.com" => {
            rx!(r"^/s/[A-Za-z0-9]+$").is_match(p) && (site != "stackstorage.com" || host != site)
        }
        _ => false,
    };
    valid.then_some(site)
}
#[must_use]
pub fn is_container(url: &Url) -> bool {
    site_host(url).is_some()
}
#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    let site = site_host(url)?;
    if site == "mega.nz" {
        return mega::canonical(url);
    }
    let mut u = url.clone();
    u.set_scheme("https").ok()?;
    if on_domain(u.host_str()?, "pc.cd") {
        let sub = u.host_str()?.strip_suffix(".pc.cd").unwrap_or("u");
        return Url::parse(&format!(
            "https://{sub}.pcloud.com/publink/show?code={}",
            &u.path()[1..]
        ))
        .ok();
    }
    if site == "box.com" {
        u.set_host(Some("app.box.com")).ok()?;
        u.set_path(&u.path().replacen("/shared/", "/s/", 1));
    }
    Some(u)
}
#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    canonical(url).map(Into::into)
}

type Web<'a> = Session<'a, dyn Api + 'a>;
type Result<T> = std::result::Result<T, Error>;
fn parse(raw: &str) -> Result<Url> {
    parse_http_url(raw, None).ok_or(Error::Protocol)
}
fn json(raw: &str) -> Result<Value> {
    serde_json::from_str(raw).map_err(|_| Error::Protocol)
}
fn string(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::to_owned)
        .or_else(|| v.as_u64().map(|n| n.to_string()))
}
fn id(v: &Value) -> Result<String> {
    string(v).ok_or(Error::Protocol)
}
fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}
fn rows(v: &Value) -> Result<&Vec<Value>> {
    v.as_array().ok_or(Error::Protocol)
}
fn checked(page: Page) -> Result<Page> {
    match page.status {
        404 | 410 => Err(Error::NotFound),
        401 => Err(Error::AccountRequired),
        429 => Err(Error::RateLimited(None)),
        _ if rx!(r#"(?i)(g-recaptcha|h-captcha|captcha_required)"#).is_match(&page.body) => {
            Err(Error::CaptchaRequired)
        }
        _ if page.url.path().contains("/login") => Err(Error::AccountRequired),
        403 => Err(Error::Restricted),
        200..=299 => Ok(page),
        _ => Err(Error::Protocol),
    }
}
fn get(web: &mut Web<'_>, url: &Url) -> Result<Page> {
    checked(web.page(Method::Get, url)?)
}
fn data(web: &mut Web<'_>, url: &Url) -> Result<Value> {
    json(&get(web, url)?.body)
}
fn allowed(h: &str) -> bool {
    family(h).is_some() || h == "api.onedrive.com"
}
struct List<'a> {
    options: &'a Options,
    items: Vec<Entry>,
    title: Option<String>,
    pages: usize,
}
impl List<'_> {
    fn more(&self) -> bool {
        self.items.len() < self.options.max_items
    }
    fn page(&mut self) -> bool {
        if !self.more() || self.pages >= self.options.max_pages {
            return false;
        }
        self.pages += 1;
        true
    }
    fn add(&mut self, url: Url, name: Option<String>, size: Option<u64>, dir: Option<String>) {
        if self.more() {
            self.items.push(
                Entry::new(url)
                    .with_name(name)
                    .with_size(size)
                    .with_subdir(dir)
                    .with_package(self.title.clone()),
            );
        }
    }
}
pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output> {
    let net = Net::new(Scope {
        label: "cloud folders",
        loopback_var: LOOPBACK_VAR,
        media: allowed,
        plain_media: false,
    })?;
    run(url, options, cancel, &net)
}
fn run(url: &Url, options: &Options, cancel: &CancelToken, api: &dyn Api) -> Result<Output> {
    let site = site_host(url).ok_or(Error::InvalidUrl)?;
    let u = canonical(url).ok_or(Error::InvalidUrl)?;
    let mut web = Session::new(api, Some(cancel), redirects(site));
    web.check()?;
    let mut out = List {
        options,
        items: vec![],
        title: None,
        pages: 0,
    };
    if options.max_pages == 0 || options.max_items == 0 {
        return Err(Error::Empty);
    }
    match site {
        "mega.nz" => mega::crawl(&mut web, &u, &mut out)?,
        "pcloud.com" if url.host_str().is_some_and(|h| on_domain(h, "pc.cd")) => {
            out.add(u, None, None, None);
        }
        "pcloud.com" => listings::pcloud(&mut web, &u, &mut out)?,
        "disk.yandex.net" => listings::yandex(&mut web, &u, &mut out)?,
        "cloud.mail.ru" => listings::mail(&mut web, &u, &mut out)?,
        "onedrive.live.com" => listings::drive(&mut web, u, &mut out)?,
        "terabox.com" => listings::tera(&mut web, &u, &mut out)?,
        "icedrive.net" => pages::ice(&mut web, &u, &mut out)?,
        "box.com" => pages::boxed(&mut web, &u, &mut out)?,
        "stackstorage.com" => pages::stack(&mut web, &u, &mut out)?,
        "dropbox.com" => pages::dropbox(&mut web, &u, &mut out)?,
        "allsync.com" => pages::allsync(&mut web, &u, &mut out)?,
        _ => return Err(Error::Unsupported),
    }
    web.check()?;
    if out.items.is_empty() {
        return Err(Error::Empty);
    }
    Ok(Output::finish(out.title, out.items, options.max_items))
}
