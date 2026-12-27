use crate::{
    crawl::{Entry, Error, Options, Output, parse_http_url},
    hostweb::{
        Api, Method, Net, Page, Scope, Session,
        text::{decode, first, rx, size},
    },
    providers::on_domain,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use http::{HeaderMap, HeaderValue};
use jd_form::cancel::CancelToken;
use serde_json::Value;
use url::Url;

mod baidu;
mod chomik;
mod html;
mod listings;
mod shares;
#[cfg(test)]
mod tests;

pub const LOOPBACK_VAR: &str = "JD_DEC_FOLDERS_CLOUD_MORE_ALLOW_LOOPBACK";

macro_rules! sites {
    ($($site:literal $(| $alias:literal)*),+ $(,)?)=>{
        pub const ALL_DOMAINS:&[&str]=&[$($site,$($alias,)*)+];
        fn family(host:&str)->Option<&'static str>{
            $(if on_domain(host,$site) $(|| on_domain(host,$alias))* {return Some($site);})+
            None
        }
        fn scope(site:&str)->fn(&str)->bool{
            match site {
                $($site=>|h|family(h)==Some($site) || ($site=="pornoid.cz" && h=="api.datoid.cz"),)+
                _=>|_|false
            }
        }
    }
}
sites!(
    "adrive.com",
    "alldebrid.com"
        | "alldebrid.fr"
        | "alldebrid.org"
        | "alldebrid.it"
        | "alldebrid.de"
        | "alldebrid.es",
    "amazon.com"
        | "amazon.de"
        | "amazon.es"
        | "amazon.com.au"
        | "amazon.co.uk"
        | "amazon.fr"
        | "amazon.ca"
        | "amazon.it",
    "baseshare.com",
    "bigfile.cc",
    "blockfilestore.com",
    "chomikuj.pl" | "chomikujpagedecrypt.pl",
    "cloud.1und1.de",
    "cloudup.com",
    "copycase.com",
    "uxlo.com",
    "ctfile.com"
        | "ctdisk.com"
        | "400gb.com"
        | "pipipan.com"
        | "t00y.com"
        | "bego.cc"
        | "72k.us"
        | "tc5.us"
        | "545c.com"
        | "sn9.us"
        | "089u.com"
        | "u062.com"
        | "474b.com"
        | "590m.com"
        | "n802.com",
    "data.hu",
    "datoid.cz" | "datoid.sk" | "datoid.com",
    "pornoid.cz" | "pornoid.sk",
    "depositfiles.com" | "depositfiles.org" | "dfiles.eu" | "dfiles.ru" | "dfiles.com",
    "download.ru",
    "freedisc.pl",
    "ipfs.io" | "cloudflare-ipfs.com" | "ipfs.video" | "gateway.ipfs.io",
    "pan.baidu.com" | "yun.baidu.com",
    "torbox.app",
    "nzbindex.com",
    "microsoft.com" | "go.microsoft.com"
);

fn cid(s: &str) -> bool {
    rx!(r"(?-i)^(?:Qm[1-9A-HJ-NP-Za-km-z]{44}|b[a-z2-7]+)$").is_match(s)
}

#[must_use]
pub fn site_host(u: &Url) -> Option<&'static str> {
    if u.port().is_some() || !u.username().is_empty() || u.password().is_some() {
        return None;
    }
    let h = u.host_str()?;
    if u.scheme() == "ipfs" {
        return (cid(h) && u.query().is_none() && u.path() != "/").then_some("ipfs.io");
    }
    if !matches!(u.scheme(), "https" | "http") {
        return None;
    }
    let site = family(h)?;
    let bare = h.strip_prefix("www.").unwrap_or(h);
    if !ALL_DOMAINS.contains(&bare) && !matches!(site, "data.hu" | "adrive.com" | "freedisc.pl") {
        return None;
    }
    let p = &u[url::Position::BeforePath..];
    let valid = match site {
        "adrive.com" => {
            rx!(r"^(?:www[0-9]*\.)?adrive\.com$").is_match(h)
                && rx!(r"^/public/[a-z0-9]+(?:\?path=[^&]+)?$").is_match(p)
        }
        "alldebrid.com" => rx!(r"^/getMagnet/[0-9]+$").is_match(p),
        "amazon.com" => {
            rx!(r"^/(gp/|cloud)drive/share[/\?].+").is_match(p)
                || bare == "amazon.com" && rx!(r"^/clouddrive/share.+").is_match(p)
        }
        "baseshare.com" => {
            rx!(r"^/(?:[\w-]+/mixtapes/[^/]+/[0-9]+/|mixtapes/embed/id/[0-9]+)$").is_match(p)
        }
        "bigfile.cc" => rx!(r"^/[a-z]{2}/[a-z0-9]{3,}$").is_match(p),
        "blockfilestore.com" => rx!(r"^/folder/[a-f0-9-]+$").is_match(p),
        "chomikuj.pl" => {
            if bare == site {
                rx!(r#"^/[^<>"]+$"#).is_match(p)
            } else {
                h == bare && rx!(r"^/result/.+").is_match(p)
            }
        }
        "cloud.1und1.de" => h == site && rx!(r"^/ngcloud/external\?.+").is_match(p),
        "cloudup.com" => u.scheme() == "https" && rx!(r"^/c[a-z0-9_-]{10}$").is_match(p),
        "copycase.com" | "uxlo.com" => {
            rx!(r"^/folder/[a-z0-9]+(?:/folder/[a-z0-9]+)?$").is_match(p)
        }
        "ctfile.com" => rx!(r"^/(dir|d)/[0-9]+-[0-9]+").is_match(p),
        "data.hu" => rx!(r"^/dir/[a-z0-9]+$").is_match(p),
        "datoid.cz" | "pornoid.cz" => rx!(r"^/slozka/[a-z0-9]+/[a-z0-9]+$").is_match(p),
        "depositfiles.com" => rx!(r"^/(?:[a-z]+/)?folders/.+").is_match(p),
        "download.ru" => rx!(r"^/folders/[a-z0-9]{8}$").is_match(p),
        "freedisc.pl" => {
            matches!(h, "m.freedisc.pl" | "www.freedisc.pl" | "freedisc.pl")
                && rx!(r"^/[a-z0-9_-]+,d-[0-9]+(?:,[\w-]+)?$").is_match(p)
        }
        "ipfs.io" => {
            h == bare && first(rx!(r"^/ipfs/([^/?]+)(?:\?filename=.+|/.+)?$"), p).is_some_and(cid)
        }
        "pan.baidu.com" => {
            h == bare && rx!(r"^/(?:(?:share|wap)/.+|(?:s|e)/[a-z0-9_-].*)").is_match(p)
                || bare == site && rx!(r"^/s/.+").is_match(p)
        }
        "torbox.app" => {
            rx!(r"^/download\?id=[0-9]+&type=(torrents|web_downloads|usenet_downloads).+")
                .is_match(p)
        }
        "nzbindex.com" => {
            rx!(r"^/(?:(?:search/)?\?q=.+|collection/[0-9]+/[^/]+\.nzb)$").is_match(p)
        }
        "microsoft.com" => {
            if h == "go.microsoft.com" {
                rx!(r"^/fwlink/\?linkid=[0-9]+$").is_match(p)
            } else {
                bare == site
                    && rx!(r"^/(en-us|de-de)/download/(details|confirmation)\.aspx\?id=[0-9]+$")
                        .is_match(p)
            }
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
    if url.scheme() == "ipfs" {
        return Url::parse(&format!(
            "https://ipfs.io/ipfs/{}{}",
            url.host_str()?,
            url.path()
        ))
        .ok();
    }
    let mut u = url.clone();
    u.set_scheme("https").ok()?;
    match u.host_str()? {
        "pan.baidu.com" | "yun.baidu.com" | "www.pan.baidu.com" => {
            u.set_host(Some("pan.baidu.com")).ok()?;
            u.set_path(&u.path().replacen("/wap/", "/share/", 1));
        }
        "datoid.sk" | "www.datoid.sk" => u.set_host(Some("datoid.cz")).ok()?,
        "www.chomikuj.pl" | "chomikuj.pl" => {
            u.set_host(Some("chomikuj.pl")).ok()?;
            if u.path().starts_with("//") {
                u.set_path(&u.path().replacen("//", "/", 1));
            }
        }
        "ipfs.video" => u.set_host(Some("ipfs.io")).ok()?,
        "chomikujpagedecrypt.pl" => {
            let raw = STANDARD.decode(u.path().strip_prefix("/result/")?).ok()?;
            let target = parse_http_url(std::str::from_utf8(&raw).ok()?, None)?;
            if !matches!(target.host_str()?, "www.chomikuj.pl" | "chomikuj.pl") {
                return None;
            }
            return canonical(&target);
        }
        _ if site == "microsoft.com" && u.host_str() != Some("go.microsoft.com") => {
            u.set_host(Some("www.microsoft.com")).ok()?;
            u.set_path("/en-us/download/details.aspx");
        }
        _ => {}
    }
    Some(u)
}
#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    canonical(url).map(Into::into)
}

type Result<T> = std::result::Result<T, Error>;
struct Crawl<'a> {
    web: Session<'a, dyn Api + 'a>,
    options: &'a Options,
    package: Option<String>,
    items: Vec<Entry>,
}
fn param(u: &Url, key: &str) -> Option<String> {
    u.query_pairs()
        .find(|(k, v)| k.eq_ignore_ascii_case(key) && !v.is_empty())
        .map(|(_, v)| v.into_owned())
}
fn unescape(s: &str) -> String {
    percent_encoding::percent_decode_str(s)
        .decode_utf8_lossy()
        .into_owned()
}
fn join(u: &Url, s: &str) -> Result<Url> {
    parse_http_url(s, Some(u)).ok_or(Error::Protocol)
}
fn json(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| Error::Protocol)
}
fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}
fn id(v: &Value) -> Result<String> {
    v.as_str()
        .map(str::to_owned)
        .or_else(|| v.as_u64().map(|n| n.to_string()))
        .ok_or(Error::Protocol)
}
fn rows(v: &Value) -> Result<&[Value]> {
    v.as_array().map(Vec::as_slice).ok_or(Error::Protocol)
}
fn leaf(u: &Url) -> Result<&str> {
    u.path_segments()
        .and_then(Iterator::last)
        .ok_or(Error::InvalidUrl)
}
fn checked(p: Page) -> Result<Page> {
    match p.status {
        404 | 410 => Err(Error::NotFound),
        _ if rx!(r"g-recaptcha|h-captcha|captcha_required|captcha is required|Przez roboty internetowe nasze serwery się gotują")
            .is_match(&p.body) =>
        {
            Err(Error::CaptchaRequired)
        }
        401 => Err(Error::AccountRequired),
        403 if p.url.host_str() == Some("download.ru") => Err(Error::AccountRequired),
        403 => Err(Error::Restricted),
        429 => Err(Error::RateLimited(None)),
        500.. => Err(Error::Network),
        _ if p.url.path() == "/login"
            && p.url.host_str().is_some_and(|h| on_domain(h, "adrive.com")) =>
        {
            Err(Error::NotFound)
        }
        _ if p.url.path() == "/login" => Err(Error::AccountRequired),
        200..300 => Ok(p),
        _ => Err(Error::Protocol),
    }
}
impl Crawl<'_> {
    fn get(&mut self, u: &Url) -> Result<Page> {
        checked(self.web.page(Method::Get, u)?)
    }
    fn full(&self) -> bool {
        self.items.len() >= self.options.max_items
    }
    fn add(&mut self, e: Entry) {
        if !self.full() {
            self.items.push(if e.package.is_none() {
                e.with_package(self.package.clone())
            } else {
                e
            });
        }
    }
    fn run(&mut self, site: &str, u: &Url) -> Result<()> {
        match site {
            "alldebrid.com" | "torbox.app" => Err(Error::AccountRequired),
            "download.ru" | "blockfilestore.com" | "copycase.com" | "uxlo.com" | "nzbindex.com"
            | "datoid.cz" | "pornoid.cz" => self.listing(site, u),
            "ctfile.com" => self.ctdisk(u),
            "freedisc.pl" => self.freedisc(u),
            "amazon.com" => self.amazon(u),
            "cloud.1und1.de" => self.cloud(u),
            "pan.baidu.com" => self.baidu(u),
            "cloudup.com" => self.cloudup(u),
            "microsoft.com" => self.microsoft(u),
            "ipfs.io" => self.ipfs(u),
            "chomikuj.pl" => self.chomik(u),
            _ => self.html(site, u),
        }
    }
}

fn execute(api: &dyn Api, url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output> {
    let site = site_host(url).ok_or(Error::InvalidUrl)?;
    let u = canonical(url).ok_or(Error::InvalidUrl)?;
    let mut c = Crawl {
        web: Session::new(api, Some(cancel), scope(site)),
        options,
        package: None,
        items: Vec::new(),
    };
    c.web.check()?;
    if options.max_pages == 0 || options.max_items == 0 {
        return Err(Error::Empty);
    }
    let result = c.run(site, &u);
    c.web.check()?;
    if c.items.is_empty() {
        result?;
        return Err(Error::Empty);
    }
    Ok(Output::finish(c.package, c.items, options.max_items).with_partial(result.err()))
}

pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output> {
    let site = site_host(url).ok_or(Error::InvalidUrl)?;
    let api = Net::new(Scope {
        label: "cloud folders",
        loopback_var: LOOPBACK_VAR,
        media: scope(site),
        plain_media: false,
    })?;
    execute(&api, url, options, cancel)
}
fn ajax() -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    h
}
