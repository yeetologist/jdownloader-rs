mod api;
mod html;
#[cfg(test)]
mod tests;
mod transfers;

use crate::{
    crawl::{Entry, Error, Options, Output, parse_http_url},
    hostweb::{
        Api, Method, Net, Page, Scope, Session,
        text::{decode, first, rx, size},
    },
    providers::on_domain,
};
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use serde_json::{Value, json};
use std::collections::HashSet;

pub const LOOPBACK_VAR: &str = "JD_DEC_HOSTER_FOLDERS_ALLOW_LOOPBACK";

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
    "1fichier.com" | "alterupload.com" | "cjoint.net" | "desfichiers.net" |
        "desfichiers.com" | "dfichiers.com" | "megadl.fr" | "mesfichiers.org" |
        "piecejointe.net" | "pjointe.com" | "tenvoi.com" | "dl4free.com",
    "buzzheavier.com" | "bzzhr.co" | "bzzhr.to",
    "fuckingfast.net",
    "krakenfiles.com",
    "send.now" | "send.cm" | "sendit.cloud" | "usersfiles.com" |
        "tusfiles.com" | "tusfiles.net" | "userscloud.com" | "usercdn.com",
    "sendgb.com",
    "sendspace.com",
    "swisstransfer.com",
    "wetransfer.com" | "we.tl" | "shorturls.wetransfer.com" | "go.wetransfer.com" |
        "boards.wetransfer.com" | "collect.wetransfer.com",
    "gigafile.nu",
    "xgf.nu",
    "grosfichiers.com" | "grosfi.ch",
    "nitroflare.com" | "nitroflare.net" | "nitro.download",
    "alfafile.net",
    "fileditchalbums.st",
    "anon.services",
    "dood.re" | "doods.pro" | "dood.so" | "doodstream.com" |
        "dood.to" | "doodapi.com" | "dood.watch" | "dood.cx" |
        "doodstream.co" | "dood.la" | "dood.ws" | "dood.pm" |
        "dood.sh" | "dood.one" | "dood.tech" | "dood.wf" |
        "dood.yt" | "dooood.com" | "ds2play.com" | "ds2video.com" |
        "d0o0d.com" | "do0od.com" | "d0000d.com" | "d000d.com" |
        "dood.li" | "dood.work" | "dooodster.com" | "vidply.com" |
        "do7go.com" | "all3do.com" | "doply.net" | "vide0.net" |
        "vvide0.com" | "d-s.io" | "dsvplay.com" | "myvidplay.com" |
        "playmogo.com",
    "dropmb.com",
    "mega.dp.ua" | "mega2.dp.ua" | "mega2.cc",
    "mountfile.net",
    "webshare.cz",
    "transfer.it",
    "wesendit.com" | "w-si.link",
}

fn family(host: &str) -> Option<&'static str> {
    if on_domain(host, "wetransfer.com") && rx!(r"^(?:[\w+-]+\.)?wetransfer\.com$").is_match(host) {
        return Some("wetransfer.com");
    }
    if rx!(r"^[0-9]+\.gigafile\.nu$").is_match(host) {
        return Some("gigafile.nu");
    }
    if let Some(domain) = host.strip_prefix("video.") {
        return primary(domain).filter(|v| *v == "mega.dp.ua");
    }
    let site = primary(host.strip_prefix("www.").unwrap_or(host))?;
    match site {
        "gigafile.nu" => None,
        "transfer.it" | "wetransfer.com" if host.starts_with("www.") => None,
        _ => Some(site),
    }
}

fn matches_path(url: &Url, site: &str) -> bool {
    let host = url.host_str().unwrap_or_default();
    let path = url.path();
    let pattern = match site {
        "1fichier.com" => rx!(r"^/(?:[a-z]{2}/)?dir/[a-z0-9]+$"),
        "buzzheavier.com" | "fuckingfast.net" => rx!(r"^/[a-z0-9]{12}$"),
        "krakenfiles.com" => rx!(r"^/profiles/[a-z0-9_]+.*$"),
        "send.now" => rx!(r"^/[es]/.+$"),
        "sendgb.com" if path == "/upload/" => {
            return url
                .query()
                .is_some_and(|q| rx!(r"^utm_source=[a-z0-9]+$").is_match(q));
        }
        "sendgb.com" => rx!(r"^/(?:(?:[a-z]{2}/)?download/)?[a-z0-9]+$"),
        "sendspace.com" => rx!(r"^/(?:folder/[a-z0-9]+|filegroup/[a-z0-9%]+)$"),
        "swisstransfer.com" => rx!(r"^/dl?/[a-z0-9-]+$"),
        "wetransfer.com"
            if matches!(
                host,
                "we.tl" | "shorturls.wetransfer.com" | "go.wetransfer.com"
            ) && !path.starts_with("/downloads/") =>
        {
            rx!(r"^/[a-z0-9_-]+$")
        }
        "wetransfer.com"
            if matches!(host, "boards.wetransfer.com" | "collect.wetransfer.com")
                && path.starts_with("/board/") =>
        {
            rx!(r"^/board/[a-z0-9]+$")
        }
        "wetransfer.com" if host != "we.tl" => {
            rx!(r"^/downloads/[a-f0-9]{46}/(?:[a-f0-9]{46}/)?[a-f0-9]{4,12}$")
        }
        "gigafile.nu" => rx!(r"^/[0-9]+-[a-z0-9]+$"),
        "xgf.nu" => rx!(r"^/[a-z0-9]+$"),
        "grosfichiers.com" => rx!(r"^/[a-z0-9]+(?:_[a-z0-9]+)?$"),
        "nitroflare.com" => rx!(r"^/folder/[0-9]+/[a-z0-9=]+$"),
        "alfafile.net" => rx!(r"^/folder/[a-z0-9]+$"),
        "fileditchalbums.st" => rx!(r"^/[a-z0-9]{10}$"),
        "anon.services" => rx!(r"^/folder/[a-f0-9-]{32,}.*$"),
        "dood.re" => rx!(r"^/f/[a-z0-9]+$"),
        "dropmb.com" => rx!(r"^/share/[a-z0-9]+$"),
        "mega.dp.ua" if host.starts_with("video.") => {
            return path == "/"
                && url
                    .query()
                    .is_some_and(|q| rx!(r"^video=[a-z0-9_-]+$").is_match(q));
        }
        "mega.dp.ua" => rx!(r"^/(?:[a-z]{2}/)?[a-z0-9]{3,}$"),
        "mountfile.net" => rx!(r"^/d/[a-z0-9]+$"),
        "webshare.cz" if path == "/" => {
            return url
                .fragment()
                .is_some_and(|f| rx!(r"^/folder/[a-z0-9]{8,}$").is_match(f));
        }
        "webshare.cz" => rx!(r"^/folder/[a-z0-9]{8,}$"),
        "transfer.it" => rx!(r"^/t/[a-z0-9_-]{12,}$"),
        "wesendit.com" => rx!(r"^/(?:dl/)?[a-z0-9]+(?:/[a-z0-9]+)?$"),
        _ => return false,
    };
    pattern.is_match(path)
}

#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || url.password().is_some()
        || !url.username().is_empty()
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
    if site == "webshare.cz" && url.path() == "/" {
        out.set_path(url.fragment()?);
    }
    out.set_fragment(None);
    if site == "send.now" {
        out.set_path(&url.path().replacen("/e/", "/s/", 1));
    }
    if site == "sendgb.com" && url.path() == "/upload/" {
        out.set_path(&format!("/download/{}", url.query()?.split_once('=')?.1));
        out.set_query(None);
    }
    Some(out)
}

#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    let mut u = canonical(url)?;
    if !u.host_str()?.starts_with("video.") {
        u.set_query(None);
    }
    Some(u.into())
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
fn field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v[key].as_str().filter(|s| !s.is_empty())
}
fn required<'a>(v: &'a Value, key: &str) -> Result<&'a str, Error> {
    field(v, key).ok_or(Error::Protocol)
}
fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}
fn string(v: &Value) -> Result<String, Error> {
    v.as_str()
        .map(str::to_owned)
        .or_else(|| number(v).map(|n| n.to_string()))
        .ok_or(Error::Protocol)
}
fn files(v: &Value) -> Result<&[Value], Error> {
    v["files"]
        .as_array()
        .map(Vec::as_slice)
        .ok_or(Error::Protocol)
}
fn selected(url: &Url, id: &str) -> Url {
    let mut u = url.clone();
    u.set_fragment(Some(&format!("jd-file={id}")));
    u
}
fn form(key: &str, value: &str) -> String {
    url::form_urlencoded::Serializer::new(String::new())
        .append_pair(key, value)
        .finish()
}
fn checked(p: Page) -> Result<Page, Error> {
    match p.status {
        404 | 410 => Err(Error::NotFound),
        401 | 403 => Err(Error::Restricted),
        429 | 503 => Err(Error::RateLimited(None)),
        200..=299 => Ok(p),
        _ => Err(Error::Protocol),
    }
}
fn get(web: &mut Web<'_>, url: &Url) -> Result<Page, Error> {
    checked(web.page(Method::Get, url)?)
}
fn json_body(body: &str) -> Result<Value, Error> {
    serde_json::from_str(body).map_err(|_| Error::Protocol)
}
fn json_post(
    web: &mut Web<'_>,
    url: &Url,
    data: &Value,
    mut headers: HeaderMap,
) -> Result<Page, Error> {
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    Ok(web.page_with_headers(Method::Post(data.to_string()), url, &headers)?)
}
impl Folder<'_> {
    fn id(&self) -> &str {
        self.url.path().rsplit('/').next().unwrap_or_default()
    }
    fn add(&mut self, entry: Entry) {
        if self.items.len() < self.options.max_items && self.seen.insert(entry.url.clone()) {
            let package = entry.package.clone().or_else(|| self.package.clone());
            self.items.push(entry.with_package(package));
        }
    }
    fn full(&self) -> bool {
        self.items.len() >= self.options.max_items
    }
    fn run(&mut self, web: &mut Web<'_>) -> Result<(), Error> {
        match self.site {
            "sendgb.com" | "dropmb.com" | "anon.services" | "nitroflare.com" | "webshare.cz"
            | "wesendit.com" => self.api(web),
            "swisstransfer.com" | "wetransfer.com" | "transfer.it" | "xgf.nu" | "gigafile.nu" => {
                self.transfer(web)
            }
            _ => self.html(web),
        }
    }
}

fn allowed(host: &str) -> bool {
    family(host).is_some()
        || matches!(
            host,
            "api.sendgb.com"
                | "api-prod.wesendit.com"
                | "api.wetransfermobile.com"
                | "bt7.api.mega.co.nz"
        )
}
fn scope(site: &str) -> fn(&str) -> bool {
    match site {
        "swisstransfer.com" => |h| h == "www.swisstransfer.com",
        "sendgb.com" => |h| h == "api.sendgb.com",
        "dropmb.com" => |h| h == "dropmb.com",
        "anon.services" => |h| h == "anon.services",
        "transfer.it" => |h| h == "bt7.api.mega.co.nz",
        "1fichier.com" => |h| h == "1fichier.com",
        "nitroflare.com" => |h| family(h) == Some("nitroflare.com"),
        "mega.dp.ua" => |h| family(h) == Some("mega.dp.ua"),
        "wetransfer.com" => |h| family(h) == Some("wetransfer.com"),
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
    let pages: fn(&str) -> bool = if site == "wetransfer.com" && url.path().starts_with("/board/") {
        |h| h == "api.wetransfermobile.com"
    } else {
        scope(site)
    };
    let mut web = Session::new(api, Some(cancel), pages);
    web.check()?;
    if options.max_pages == 0 || options.max_items == 0 {
        return Err(Error::Empty);
    }
    let mut folder = Folder {
        url: canonical(url).ok_or(Error::InvalidUrl)?,
        site,
        options,
        items: vec![],
        seen: HashSet::new(),
        package: None,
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
        label: "hoster folder",
        loopback_var: LOOPBACK_VAR,
        media: allowed,
        plain_media: false,
    })?;
    execute(url, options, cancel, &net)
}
