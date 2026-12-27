use crate::{
    crawl::{Entry, Error, Options, Output, parse_http_url},
    hostweb::{
        Api, Method, Net, Page, Scope, Session,
        text::{decode, first, rx, safe_component},
    },
    providers::on_domain,
};
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use serde_json::{Value, json};
use std::collections::HashSet;
use url::Url;

mod audio;
mod routes;
#[cfg(test)]
mod tests;
mod video;

pub use routes::{ALL_DOMAINS, canonical, is_container, link_id, site_host};
pub const LOOPBACK_VAR: &str = "JD_DEC_AUDIO_VIDEO_ALLOW_LOOPBACK";
type Web<'a> = Session<'a, dyn Api + 'a>;
type Result<T> = std::result::Result<T, Error>;

fn parse(raw: &str) -> Result<Url> {
    parse_http_url(raw, None).ok_or(Error::Protocol)
}
fn param(u: &Url, key: &str) -> Option<String> {
    u.query_pairs()
        .find(|(k, v)| k == key && !v.is_empty())
        .map(|(_, v)| v.into_owned())
}
fn field<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| v.pointer(k)?.as_str().filter(|s| !s.is_empty()))
}
fn id(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::to_owned)
        .or_else(|| v.as_u64().map(|n| n.to_string()))
}
fn rows(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
fn state(raw: &str) -> Option<Value> {
    serde_json::Deserializer::from_str(raw.trim_start())
        .into_iter()
        .next()?
        .ok()
}
fn checked(p: Page) -> Result<Page> {
    match p.status {
        404 | 410 => Err(Error::NotFound),
        401 => Err(Error::AccountRequired),
        429 => Err(Error::RateLimited(None)),
        403 | 451 => Err(Error::Restricted),
        _ if p.url.path().starts_with("/login") => Err(Error::AccountRequired),
        _ if rx!(r#"captcha_required|g-recaptcha-response"#).is_match(&p.body) => {
            Err(Error::CaptchaRequired)
        }
        _ if rx!(r#"password_required|type=["']password["']"#).is_match(&p.body) => {
            Err(Error::PasswordRequired)
        }
        200..=299 => Ok(p),
        _ => Err(Error::Protocol),
    }
}
fn get(web: &mut Web<'_>, u: &Url) -> Result<Page> {
    checked(web.page(Method::Get, u)?)
}
fn data(raw: &str) -> Result<Value> {
    let v = state(raw).ok_or(Error::Protocol)?;
    let status = field(
        &v,
        &[
            "/error/code",
            "/error/message",
            "/error",
            "/status",
            "/results/status",
            "/message",
            "/statusMsg",
        ],
    );
    match status.map(str::to_ascii_lowercase).as_deref() {
        Some("private" | "login_required" | "unauthorized") => Err(Error::AccountRequired),
        Some("suspended" | "deleted" | "not_found" | "not found" | "video_not_found") => {
            Err(Error::NotFound)
        }
        Some("rate_limit" | "rate_limited" | "too many requests") => Err(Error::RateLimited(None)),
        Some("geo_blocked" | "geoblocked" | "forbidden" | "dm007" | "dm008") => {
            Err(Error::Restricted)
        }
        _ if v["geo_blocked"] == true || v["area_limit"] == 1 => Err(Error::Restricted),
        _ if v["private"] == true => Err(Error::AccountRequired),
        _ if !v["error"].is_null() && v["error"] != false => Err(Error::Protocol),
        _ => Ok(v),
    }
}
fn api(web: &mut Web<'_>, u: &Url) -> Result<Value> {
    data(&get(web, u)?.body)
}
struct List<'a> {
    source: &'a Url,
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
    fn add(&mut self, raw: &str, name: Option<&str>) {
        if self.full() {
            return;
        }
        let Some(u) = parse_http_url(raw, Some(self.source)) else {
            return;
        };
        if u.port().is_some()
            || !u.host_str().is_some_and(routes::media)
            || !self.seen.insert(u.clone())
        {
            return;
        }
        self.items.push(
            Entry::new(u)
                .with_name(name.map(decode))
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
        let items = self
            .items
            .into_iter()
            .map(|e| {
                e.with_package(self.title.clone())
                    .with_subdir(self.title.clone())
            })
            .collect();
        Ok(Output::finish(self.title, items, self.options.max_items).with_partial(result.err()))
    }
}
pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output> {
    let net = Net::new(Scope {
        label: "audio/video",
        loopback_var: LOOPBACK_VAR,
        media: routes::allowed,
        plain_media: false,
    })?;
    run(url, options, cancel, &net)
}
fn run(url: &Url, options: &Options, cancel: &CancelToken, net: &dyn Api) -> Result<Output> {
    let site = site_host(url).ok_or(Error::InvalidUrl)?;
    let u = canonical(url).ok_or(Error::InvalidUrl)?;
    let scope: fn(&str) -> bool = if site == "redgifs.com" {
        |h| h == "api.redgifs.com"
    } else {
        routes::scope(site)
    };
    let mut web = Session::new(net, Some(cancel), scope);
    web.check()?;
    if options.max_items == 0 || options.max_pages == 0 {
        return Err(Error::Empty);
    }
    let mut out = List {
        source: &u,
        options,
        title: None,
        items: Vec::new(),
        seen: HashSet::new(),
    };
    let result = match site {
        "soundcloud.com" => audio::soundcloud(&mut web, &mut out),
        "bandcamp.com" => audio::bandcamp(&mut web, &mut out),
        "audiomack.com" => audio::audiomack(&mut web, &mut out),
        "jamendo.com" => audio::jamendo(&mut web, &mut out),
        "mixcloud.com" => audio::mixcloud(&mut web, &mut out),
        "redgifs.com" => video::redgifs(&mut web, &mut out),
        "dailymotion.com" => video::daily(&mut web, &mut out),
        "coub.com" => video::coub(&mut web, &mut out),
        "nicovideo.jp" => video::nico(&mut web, &mut out),
        "bilibili.com" => video::bilibili(&mut web, &mut out),
        "tiktok.com" => video::tiktok(&mut web, &mut out),
        "twitch.tv" => video::twitch(&mut web, &mut out),
        "vimeo.com" | "vimeopro.com" => video::vimeo(&mut web, &mut out),
        _ => Err(Error::Unsupported),
    };
    web.check()?;
    out.finish(result)
}
