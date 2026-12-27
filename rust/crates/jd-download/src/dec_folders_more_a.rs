mod api;
mod factory;
mod html;
mod listings;
mod routes;
mod shares;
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
pub use routes::{ALL_DOMAINS, canonical, is_container, link_id, site_host};
use serde_json::Value;
use std::collections::HashSet;

pub const LOOPBACK_VAR: &str = "JD_DEC_FOLDERS_MORE_A_ALLOW_LOOPBACK";
type Web<'a> = Session<'a, dyn Api + 'a>;
type ResultOf<T = ()> = Result<T, Error>;
struct Folder<'a> {
    url: Url,
    site: &'static str,
    options: &'a Options,
    package: Option<String>,
    items: Vec<Entry>,
    seen: HashSet<Url>,
}
fn url(raw: &str) -> ResultOf<Url> {
    parse_http_url(raw, None).ok_or(Error::Protocol)
}
fn join(base: &Url, path: &str) -> ResultOf<Url> {
    parse_http_url(path, Some(base)).ok_or(Error::Protocol)
}
fn field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v[key].as_str().filter(|s| !s.is_empty())
}
fn required<'a>(v: &'a Value, key: &str) -> ResultOf<&'a str> {
    field(v, key).ok_or(Error::Protocol)
}
fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}
fn id(v: &Value) -> ResultOf<String> {
    v.as_str()
        .map(str::to_owned)
        .or_else(|| number(v).map(|n| n.to_string()))
        .ok_or(Error::Protocol)
}
fn list(v: &Value) -> ResultOf<&[Value]> {
    v.as_array().map(Vec::as_slice).ok_or(Error::Protocol)
}
fn json(body: &str) -> ResultOf<Value> {
    serde_json::from_str(body).map_err(|_| Error::Protocol)
}
fn checked(p: Page) -> ResultOf<Page> {
    match p.status {
        404 | 410 => Err(Error::NotFound),
        429 | 503 => Err(Error::RateLimited(None)),
        _ if rx!(r#"g-recaptcha|h-captcha|cf-turnstile|captcha required"#).is_match(&p.body) => {
            Err(Error::CaptchaRequired)
        }
        401 => Err(Error::AccountRequired),
        403 => Err(Error::Restricted),
        200..=299 => Ok(p),
        _ => Err(Error::Protocol),
    }
}
fn get(web: &mut Web<'_>, u: &Url) -> ResultOf<Page> {
    checked(web.page(Method::Get, u)?)
}
fn post(web: &mut Web<'_>, u: &Url, params: &[(&str, &str)]) -> ResultOf<Page> {
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(params.iter().copied())
        .finish();
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    checked(web.page_with_headers(Method::Post(body), u, &headers)?)
}
fn file(u: Url, name: Option<&str>, bytes: Option<u64>) -> Entry {
    Entry::new(u)
        .with_name(name.map(|s| decode(s.trim())))
        .with_size(bytes)
}
fn leaf(u: &Url) -> &str {
    u.path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
}
fn selected(mut u: Url, key: &str) -> Url {
    u.set_fragment(Some(&format!("jd-file={key}")));
    u
}
impl Folder<'_> {
    fn full(&self) -> bool {
        self.items.len() >= self.options.max_items
    }
    fn add(&mut self, e: Entry) {
        if !self.full() && self.seen.insert(e.url.clone()) {
            self.items.push(e.with_package(self.package.clone()));
        }
    }
    fn child(&mut self, u: Url, name: &str) {
        if u == self.url {
            return;
        }
        let path = self
            .package
            .as_ref()
            .map_or_else(|| name.to_owned(), |p| format!("{p}/{name}"));
        self.add(Entry::new(u).with_subdir(Some(path)));
    }
    fn password(&self) -> ResultOf<&str> {
        self.options
            .password
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or(Error::PasswordRequired)
    }
    fn run(&mut self, w: &mut Web<'_>) -> ResultOf {
        match self.site {
            "high-way.me" => Err(Error::AccountRequired),
            "cloud.saikoanimes.net" => self.cloud(w),
            "download.saikoanimes.net" | "storage.saikoanimes.net" => self.drive(w),
            "fshare.vn" => self.fshare(w),
            "filer.net" => self.filer(w),
            "transfert.free.fr" => self.free(w),
            "koofr.net" => self.koofr(w),
            "livedrive.com" => self.live(w),
            "fromsmash.com" => self.smash(w),
            "luscious.net" => self.album(w),
            "filefactory.com" => self.factory(w),
            "hulkshare.com" => self.hulk(w),
            _ => self.html(w),
        }
    }
}
fn execute(u: &Url, options: &Options, cancel: &CancelToken, api: &dyn Api) -> ResultOf<Output> {
    let site = site_host(u).ok_or(Error::InvalidUrl)?;
    let mut web = Session::new(api, Some(cancel), routes::scope(site));
    web.check()?;
    if options.max_items == 0 || options.max_pages == 0 {
        return Err(Error::Empty);
    }
    let mut f = Folder {
        url: canonical(u).ok_or(Error::InvalidUrl)?,
        site,
        options,
        package: None,
        items: vec![],
        seen: HashSet::new(),
    };
    let result = f.run(&mut web);
    web.check()?;
    if f.items.is_empty() {
        result?;
        return Err(Error::Empty);
    }
    Ok(Output::finish(f.package, f.items, options.max_items).with_partial(result.err()))
}
pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output, Error> {
    let site = site_host(url).ok_or(Error::InvalidUrl)?;
    let net = Net::new(Scope {
        label: "folder or album",
        loopback_var: LOOPBACK_VAR,
        media: routes::scope(site),
        plain_media: false,
    })?;
    execute(url, options, cancel, &net)
}
