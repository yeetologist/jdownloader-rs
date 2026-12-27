use crate::{
    crawl::{Entry, Error, Options, Output, parse_http_url},
    hostweb::{
        Api, Method, Net, Scope, Session,
        text::{decode, first, rx, safe_component},
    },
    providers::on_domain,
};
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use serde_json::{Value, json};
use std::collections::HashSet;
use url::Url;

mod broadcasters;
mod catalogs;
mod routes;
#[cfg(test)]
mod tests;
mod trailers;

pub use routes::{ALL_DOMAINS, canonical, is_container, link_id, site_host};
pub const LOOPBACK_VAR: &str = "JD_DEC_STREAMING_MEDIA_ALLOW_LOOPBACK";
type Web<'a> = Session<'a, dyn Api + 'a>;
type Result<T> = std::result::Result<T, Error>;

fn parse(raw: &str) -> Result<Url> {
    parse_http_url(raw, None).ok_or(Error::Protocol)
}
fn data(raw: &str) -> Result<Value> {
    serde_json::from_str(raw).map_err(|_| Error::Protocol)
}
fn rows(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
fn id(v: &Value) -> Result<String> {
    v.as_u64()
        .map(|n| n.to_string())
        .or_else(|| {
            v.as_str()
                .filter(|s| rx!(r"^[a-z0-9_-]+$").is_match(s))
                .map(str::to_owned)
        })
        .ok_or(Error::Protocol)
}
fn leaf(url: &Url) -> Result<&str> {
    url.path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .ok_or(Error::InvalidUrl)
}
fn request(web: &mut Web<'_>, url: &Url, method: Method, headers: &HeaderMap) -> Result<String> {
    let p = web.page_with_headers(method, url, headers)?;
    match p.status {
        400 if url.host_str() == Some("api.lixstreamingcaio.com") => {
            Err(Error::RateLimited(Some(std::time::Duration::from_mins(15))))
        }
        400 | 404 | 410 => Err(Error::NotFound),
        401 => Err(Error::AccountRequired),
        403 | 422 | 451 => Err(Error::Restricted),
        200..=299 if p.url.path().starts_with("/login") => Err(Error::AccountRequired),
        200..=299 => Ok(p.body),
        _ => Err(Error::Protocol),
    }
}
fn get(web: &mut Web<'_>, url: &Url) -> Result<String> {
    request(web, url, Method::Get, &HeaderMap::new())
}
fn api(web: &mut Web<'_>, raw: &str) -> Result<Value> {
    data(&get(web, &parse(raw)?)?)
}
fn post(web: &mut Web<'_>, raw: &str, body: String, source: &Url) -> Result<Value> {
    let mut headers = crate::crawl::referer_headers(source);
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    data(&request(web, &parse(raw)?, Method::Post(body), &headers)?)
}
struct List<'a> {
    source: &'a Url,
    cancel: &'a CancelToken,
    options: &'a Options,
    title: Option<String>,
    items: Vec<Entry>,
    seen: HashSet<Url>,
}
impl List<'_> {
    fn full(&self) -> bool {
        self.items.len() >= self.options.max_items
    }
    fn title(&mut self, name: Option<&str>) {
        if let Some(t) = name.and_then(|s| safe_component(&decode(s))) {
            self.title = Some(t);
        }
    }
    fn html_title(&mut self, html: &str) {
        self.title(
            first(
                rx!(r#"property=["']og:title["']\s+content=["']([^"']+)"#),
                html,
            )
            .or_else(|| first(rx!(r"<title>\s*(.*?)\s*</title>"), html)),
        );
    }
    fn add(&mut self, raw: &str, name: Option<String>, size: Option<u64>) {
        if self.full() {
            return;
        }
        let Some(url) = parse_http_url(raw, Some(self.source)) else {
            return;
        };
        if url.port().is_some()
            || !url.domain().is_some_and(|h| {
                h.contains('.') && !h.ends_with(".localhost") && !on_domain(h, "local")
            })
            || !self.seen.insert(url.clone())
        {
            return;
        }
        self.items.push(
            Entry::new(url)
                .with_name(name.map(|s| decode(&s)))
                .with_size(size)
                .with_package(self.title.clone())
                .with_subdir(self.title.clone())
                .with_referer(Some(self.source.clone())),
        );
    }
    fn finish(self, result: Result<()>) -> Result<Output> {
        if self.items.is_empty() {
            result?;
            return Err(Error::Empty);
        }
        if result == Err(Error::Cancelled) {
            return Err(Error::Cancelled);
        }
        Ok(
            Output::finish(self.title, self.items, self.options.max_items)
                .with_partial(result.err()),
        )
    }
}
pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output> {
    let net = Net::new(Scope {
        label: "streaming media",
        loopback_var: LOOPBACK_VAR,
        media: routes::pages,
        plain_media: false,
    })?;
    run(url, options, cancel, &net)
}
fn run(url: &Url, options: &Options, cancel: &CancelToken, net: &dyn Api) -> Result<Output> {
    let site = site_host(url).ok_or(Error::InvalidUrl)?;
    let source = canonical(url).ok_or(Error::InvalidUrl)?;
    let mut web = Session::new(net, Some(cancel), routes::scope(site));
    web.check()?;
    if options.max_pages == 0 || options.max_items == 0 {
        return Err(Error::Empty);
    }
    let mut out = List {
        source: &source,
        cancel,
        options,
        title: None,
        items: Vec::new(),
        seen: HashSet::new(),
    };
    let result = match site {
        "lixstream.com" => catalogs::lix(&mut web, &mut out),
        "bitchute.com" => catalogs::channel(&mut web, &mut out),
        "aparat.com" => catalogs::aparat(&mut web, &mut out),
        "imdb.com" => catalogs::imdb(&mut web, &mut out),
        "trailers.apple.com" => trailers::apple(&mut web, &mut out),
        "bbc.com" => broadcasters::bbc(&mut web, &mut out),
        "bbc.iplayer" => broadcasters::iplayer(&mut web, &mut out),
        "srf.ch" | "rts.ch" | "rsi.ch" | "rtr.ch" | "swissinfo.ch" => {
            broadcasters::swiss(&mut web, &mut out)
        }
        "raiplay.it" => broadcasters::rai(&mut web, &mut out),
        "rtbf.be" => broadcasters::rtbf(&mut web, &mut out),
        "flimmit.com" => Err(Error::AccountRequired),
        _ => broadcasters::france(&mut web, &mut out),
    };
    web.check()?;
    out.finish(result)
}
