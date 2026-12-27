use crate::{
    crawl::{Entry, Error, Options, Output, parse_http_url},
    hostweb::{
        Api, Method, Net, Scope, Session, redirect,
        text::{decode, first, rx},
    },
    providers::on_domain,
};
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use serde_json::{Value, json};
use std::collections::HashSet;
use url::Url;

mod audio;
mod pages;
mod routes;
#[cfg(test)]
mod tests;
mod video;
mod zdf;

pub use routes::{ALL_DOMAINS, canonical, is_container, link_id, site_host};
pub const LOOPBACK_VAR: &str = "JD_DEC_MEDIATHEK_DACH_ALLOW_LOOPBACK";
type Result<T> = std::result::Result<T, Error>;
type Web<'a> = Session<'a, dyn Api + 'a>;

fn parse(s: &str) -> Result<Url> {
    parse_http_url(s, None).ok_or(Error::Protocol)
}
fn field<'a>(v: &'a Value, paths: &[&str]) -> Option<&'a str> {
    paths
        .iter()
        .find_map(|p| v.pointer(p)?.as_str().filter(|s| !s.is_empty()))
}
fn rows(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
fn checked(status: u16) -> Result<()> {
    match status {
        200..=299 => Ok(()),
        400 | 404 | 410 => Err(Error::NotFound),
        401 => Err(Error::AccountRequired),
        403 | 451 => Err(Error::Restricted),
        429 => Err(Error::RateLimited(None)),
        _ => Err(Error::Protocol),
    }
}
fn body(web: &mut Web<'_>, u: &Url) -> Result<String> {
    if rx!(r"\.xml$").is_match(u.path()) {
        web.check()?;
        if u.scheme() != "https"
            || !u.host_str().is_some_and(routes::allowed)
            || u.port().is_some()
            || !u.username().is_empty()
            || u.password().is_some()
        {
            return Err(Error::Protocol);
        }
        let response = web
            .api
            .get(u, &HeaderMap::new(), None)
            .map_err(|_| Error::Network)?;
        checked(response.status().as_u16())?;
        return Ok(crate::hostweb::read_text(response)?);
    }
    let page = web.page(Method::Get, u)?;
    checked(page.status)?;
    Ok(page.body)
}
fn data(raw: &str) -> Result<Value> {
    let v: Value = serde_json::from_str(raw).map_err(|_| Error::Protocol)?;
    let status = field(
        &v,
        &[
            "/error/code",
            "/error/message",
            "/error",
            "/status",
            "/data/attributes/error/code",
            "/data/attributes/error/message",
            "/errors/0/message",
        ],
    )
    .map(str::to_ascii_lowercase);
    match status.as_deref() {
        Some(s) if s.contains("geo") || s.contains("drm") || s.contains("restrict") => {
            Err(Error::Restricted)
        }
        Some("offline" | "not_found" | "not found" | "deleted") => Err(Error::NotFound),
        _ if blocked(&v) => Err(Error::Restricted),
        _ => Ok(v),
    }
}
fn blocked(v: &Value) -> bool {
    [
        "blockedByFsk",
        "geoBlocked",
        "geoblocked",
        "geo_blocked",
        "isGeoBlocked",
        "is_geo_ip_blocked",
        "drm",
        "isDrmProtected",
        "is_drm_protected",
        "drmProtected",
    ]
    .iter()
    .any(|k| v[*k] == true)
        || v["quality"] == "QXADRM"
}
fn get(web: &mut Web<'_>, raw: &str) -> Result<Value> {
    data(&body(web, &parse(raw)?)?)
}

struct List<'a> {
    source: &'a Url,
    options: &'a Options,
    items: Vec<Entry>,
    seen: HashSet<Url>,
    title: Option<String>,
    restricted: bool,
}
impl List<'_> {
    fn full(&self) -> bool {
        self.items.len() >= self.options.max_items
    }
    fn title(&mut self, t: Option<&str>) {
        if self.title.is_none() {
            self.title = t.map(|s| decode(s.trim())).filter(|s| !s.is_empty());
        }
    }
    fn add(&mut self, raw: &str, name: Option<String>, size: Option<u64>) {
        if self.full() {
            return;
        }
        let Some(u) = parse_http_url(raw, Some(self.source)) else {
            return;
        };
        if u.path().contains("/static/geoblocking.mp4") {
            self.restricted = true;
            return;
        }
        if &u == self.source || !self.seen.insert(u.clone()) {
            return;
        }
        self.items.push(
            Entry::new(u)
                .with_name(name)
                .with_size(size)
                .with_referer(Some(self.source.clone()))
                .with_package(self.title.clone()),
        );
    }
    fn finish(self, status: Result<()>) -> Result<Output> {
        if status == Err(Error::Cancelled) || self.items.is_empty() {
            status?;
            return Err(if self.restricted {
                Error::Restricted
            } else {
                Error::Empty
            });
        }
        Ok(
            Output::finish(self.title, self.items, self.options.max_items)
                .with_partial(status.err()),
        )
    }
}
fn short(web: &Web<'_>, out: &mut List<'_>) -> Result<()> {
    let response = web
        .api
        .get(out.source, &HeaderMap::new(), None)
        .map_err(|_| Error::Network)?;
    let Some(next) = redirect(response.status(), response.headers(), out.source) else {
        checked(response.status().as_u16())?;
        return Err(Error::NotFound);
    };
    let dest = next?;
    if parse_http_url(dest.as_str(), None).is_none() || &dest == out.source {
        return Err(Error::Protocol);
    }
    out.add(dest.as_str(), None, None);
    Ok(())
}
pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output> {
    let net = Net::new(Scope {
        label: "Mediathek",
        loopback_var: LOOPBACK_VAR,
        media: routes::allowed,
        plain_media: false,
    })?;
    run(url, options, cancel, &net)
}
fn run(url: &Url, options: &Options, cancel: &CancelToken, api: &dyn Api) -> Result<Output> {
    let site = site_host(url).ok_or(Error::InvalidUrl)?;
    let u = canonical(url).ok_or(Error::InvalidUrl)?;
    let mut web = Session::new(api, Some(cancel), routes::allowed);
    web.check()?;
    if options.max_pages == 0 || options.max_items == 0 {
        return Err(Error::Empty);
    }
    let mut out = List {
        source: &u,
        options,
        items: Vec::new(),
        seen: HashSet::new(),
        title: None,
        restricted: false,
    };
    let status = match site {
        "kurz.zdf.de" | "maithinkx.de" | "ard.de" => short(&web, &mut out),
        "ardaudiothek.de" | "ardsounds.de" => audio::ard(&mut web, &mut out),
        "br.de" if u.path().trim_matches('/').split('/').count() == 4 => {
            audio::br(&mut web, &mut out)
        }
        "ardmediathek.de" => video::ard(&mut web, &mut out),
        "arte.tv" | "arte.fr" => video::arte(&mut web, &mut out),
        "kika.de" => video::kika(&mut web, &mut out),
        "zdf.de" | "zdfheute.de" | "3sat.de" | "logo.de" | "phoenix.de" => {
            zdf::crawl(&mut web, &mut out)
        }
        "orf.at" | "tvthek.orf.at" => audio::orf(&mut web, &mut out),
        _ => pages::website(&mut web, &mut out),
    };
    web.check()?;
    out.finish(status)
}
