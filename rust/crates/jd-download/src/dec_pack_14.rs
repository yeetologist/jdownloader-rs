use crate::{
    crawl::{
        Entry, Error, Options, Output, extract_href_urls, extract_plaintext_urls, parse_http_url,
        referer_headers,
    },
    hostweb::{
        Api, CookieJar, Net, Scope, read_text, redirect,
        text::{Pattern, decode, first, rx, size, url_name},
    },
    providers::on_domain,
};
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use serde_json::Value;
use std::collections::HashSet;
use url::Url;

mod aes {
    include!("dec_cloud_folders/aes.rs");
}
mod links;
mod media;
mod pages;
mod routes;
#[cfg(test)]
mod tests;
pub use routes::{ALL_DOMAINS, canonical, is_container, link_id, site_host};

pub const LOOPBACK_VAR: &str = "JD_DEC_PACK_14_BASE_URL";
type Result<T> = std::result::Result<T, Error>;

fn url(raw: &str) -> Result<Url> {
    parse_http_url(raw, None).ok_or(Error::Protocol)
}
fn join(base: &Url, raw: &str) -> Result<Url> {
    parse_http_url(raw, Some(base)).ok_or(Error::Protocol)
}
fn leaf(u: &Url) -> &str {
    u.path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
}
fn json(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| Error::Protocol)
}
fn field(v: &Value) -> Result<&str> {
    v.as_str().filter(|s| !s.is_empty()).ok_or(Error::Protocol)
}
fn rows(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
fn required<'a>(re: &Pattern, s: &'a str) -> Result<&'a str> {
    first(re, s).ok_or(Error::Protocol)
}
fn values<'a>(re: &'a Pattern, s: &'a str) -> impl Iterator<Item = &'a str> {
    re.captures_iter(s)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
}
fn title(s: &str) -> Option<String> {
    first(rx!(r"<title>\s*([^<]+?)\s*</title>"), s).map(decode)
}
struct Page {
    url: Url,
    body: String,
    direct: Option<Entry>,
    location: Option<Url>,
}
struct Crawler<'a> {
    site: &'static str,
    options: &'a Options,
    api: &'a dyn Api,
    cancel: &'a CancelToken,
    cookies: CookieJar,
    items: Vec<Entry>,
    seen: HashSet<Url>,
    title: Option<String>,
}

impl Crawler<'_> {
    fn full(&self) -> bool {
        self.items.len() >= self.options.max_items
    }
    fn push(&mut self, e: Entry) {
        if !self.full() && self.seen.insert(e.url.clone()) {
            self.items.push(e);
        }
    }
    fn add(&mut self, raw: &str) -> Result<()> {
        self.push(Entry::new(url(raw)?));
        Ok(())
    }

    fn allowed(&self, h: &str) -> bool {
        routes::domain(h) == Some(self.site)
            || match self.site {
                "solarmovie.cx" | "solarmovie.cr" | "solarmovie.one" => matches!(
                    routes::domain(h),
                    Some("solarmovie.cx" | "solarmovie.cr" | "solarmovie.one")
                ),
                "isbox.net" | "isrbx.me" => routes::sr_host(h),
                "sexuria.net" | "sexuria.org" => {
                    on_domain(h, "sexuria.net") || on_domain(h, "sexuria.org")
                }
                "sxyprn.com" | "sxyprn.net" => {
                    on_domain(h, "sxyprn.com") || on_domain(h, "sxyprn.net")
                }
                "snurl.com" | "snipurl.com" | "sn.im" | "snipr.com" => matches!(
                    routes::domain(h),
                    Some("snurl.com" | "snipurl.com" | "sn.im" | "snipr.com")
                ),
                "spiegel.de" => h == "cdn.jwplayer.com",
                _ => false,
            }
    }
    fn request(
        &mut self,
        start: &Url,
        headers: &HeaderMap,
        mut post: Option<String>,
        follow: bool,
    ) -> Result<Page> {
        let mut u = start.clone();
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            if u.scheme() != "https"
                || u.port().is_some()
                || !u.host_str().is_some_and(|h| self.allowed(h))
            {
                return Err(Error::Unsupported);
            }
            let cookie = self.cookies.header_for(&u);
            let res = if let Some(body) = post.take() {
                self.api.post(&u, headers, body, cookie)
            } else {
                self.api.get(&u, headers, cookie)
            }
            .map_err(|_| Error::Network)?;
            self.cookies.absorb(&u, res.headers());
            if let Some(loc) = redirect(res.status(), res.headers(), &u) {
                let next = url(loc?.as_str())?;
                if follow && next.host_str().is_some_and(|h| self.allowed(h)) {
                    u = next;
                    continue;
                }
                return Ok(Page {
                    url: u,
                    body: String::new(),
                    location: Some(next),
                    direct: None,
                });
            }
            return self.response(u, res);
        }
        Err(Error::Protocol)
    }
    fn response(&self, u: Url, res: crate::probe::Response) -> Result<Page> {
        match res.status().as_u16() {
            404 | 410 => return Err(Error::NotFound),
            400 if self.site == "br0wsers.com" => return Err(Error::NotFound),
            503 if matches!(
                self.site,
                "snurl.com" | "snipurl.com" | "sn.im" | "snipr.com"
            ) =>
            {
                return Err(Error::NotFound);
            }
            401 => return Err(Error::AccountRequired),
            403 if self.site == "storjshare.io" => return Err(Error::AccountRequired),
            429 | 503 => {
                return Err(Error::RateLimited(
                    res.headers()
                        .get(header::RETRY_AFTER)
                        .and_then(|h| h.to_str().ok()?.parse().ok())
                        .map(std::time::Duration::from_secs),
                ));
            }
            _ => {}
        }
        let mime = res
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|h| h.to_str().ok())
            .unwrap_or_default();
        let disp = res
            .headers()
            .get(header::CONTENT_DISPOSITION)
            .and_then(|h| h.to_str().ok())
            .unwrap_or_default();
        if res.status().is_success()
            && matches!(self.site, "sta.sh" | "br0wsers.com")
            && (disp.contains("attachment")
                || (!mime.is_empty()
                    && !mime.starts_with("text/")
                    && !mime.contains("json")
                    && !mime.contains("html")))
        {
            let name = first(rx!(r#"filename="?([^";]+)"#), disp)
                .map(str::to_owned)
                .or_else(|| url_name(leaf(&u)));
            let len = res
                .headers()
                .get(header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok()?.parse().ok());
            let entry = Entry::new(u.clone()).with_name(name).with_size(len);
            return Ok(Page {
                url: u,
                body: String::new(),
                location: None,
                direct: Some(entry),
            });
        }
        let status = res.status();
        let body = read_text(res)?;
        if rx!(r#"class=["'](?:g-recaptcha|h-captcha|cf-turnstile)["']"#).is_match(&body) {
            return Err(Error::CaptchaRequired);
        }
        if status.as_u16() == 403 {
            return Err(Error::Restricted);
        }
        if !status.is_success() {
            return Err(Error::Protocol);
        }
        Ok(Page {
            url: u,
            body,
            location: None,
            direct: None,
        })
    }
    fn get(&mut self, u: &Url) -> Result<Page> {
        let p = self.request(u, &HeaderMap::new(), None, true)?;
        if let Some(target) = &p.location {
            if self.site == "soundsnap.com"
                || target
                    .host_str()
                    .is_some_and(|h| on_domain(h, "youporn.com"))
            {
                return Err(Error::NotFound);
            }
            return Err(Error::Unsupported);
        }
        Ok(p)
    }
    fn dispatch(&mut self, u: &Url) -> Result<()> {
        match self.site {
            "stahomat.cz" | "stahomat.sk" | "streamrecorder.io" => Err(Error::AccountRequired),
            "snurl.com" | "snipurl.com" | "sn.im" | "snipr.com" => self.snurl(u),
            "sta.sh" | "spon.de" | "swrmediathek.de" | "terabytez.org" => self.redirect_link(u),
            "spiegel.de" if u.path().contains("/artikel/") => self.redirect_link(u),
            "solarmovie.cx" | "solarmovie.cr" | "solarmovie.one" => self.solar(u),
            "soundclick.com" => self.soundclick(u),
            "soundsnap.com" => self.soundsnap(u),
            "stayonline.pro" => self.stay(u),
            "storjshare.io" => self.storj(u),
            "subsource.net" => self.subsource(u),
            "stream-mdh.co" => self.stream(u),
            "spiegel.de" => self.spiegel(u),
            "ted.com" => self.ted(u),
            "isbox.net" | "isrbx.me" | "biq.to" => self.srbox(u),
            "suicidegirls.com" => self.albums(u),
            "sweetporn.org" | "sitesrip.org" | "pornrips.org" | "hdpornclub.biz" => self.sweet(u),
            "sexuria.net" | "sexuria.org" => self.sxr(u),
            "sexuria.com" => self.sexuria(u),
            "sxyprn.net" | "sxyprn.com" => self.posts(u),
            "szort.pl" => self.szort(u),
            "taiwebs.com" => self.taiwebs(u),
            "br0wsers.com" => self.browsers(u),
            _ => Err(Error::Unsupported),
        }
    }
}
fn og(s: &str) -> Option<String> {
    first(
        rx!(r#"property=["']og:title["']\s+content=["'](.*?)["']\s*/?>"#),
        s,
    )
    .map(decode)
}
fn links(s: &str, u: &Url) -> impl Iterator<Item = Url> {
    extract_href_urls(s, u)
        .into_iter()
        .chain(extract_plaintext_urls(s, Some(u)))
}
fn b64(s: &str) -> Result<Vec<u8>> {
    use base64::{
        Engine,
        engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
    };
    let raw = percent_encoding::percent_decode_str(s).decode_utf8_lossy();
    STANDARD
        .decode(raw.as_bytes())
        .or_else(|_| STANDARD_NO_PAD.decode(raw.as_bytes()))
        .map_err(|_| Error::Protocol)
}
fn decoded(s: &str) -> Result<String> {
    String::from_utf8(b64(s)?).map_err(|_| Error::Protocol)
}
fn extension(u: &Url) -> &str {
    leaf(u).rsplit_once('.').map_or("jpg", |(_, ext)| ext)
}
fn query(u: &Url, key: &str) -> Option<String> {
    u.query_pairs()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.into_owned())
}

pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output> {
    let u = canonical(url).ok_or(Error::InvalidUrl)?;
    let site = site_host(&u).ok_or(Error::InvalidUrl)?;
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    if options.max_pages == 0 || options.max_items == 0 {
        return Err(Error::Empty);
    }
    let api = Net::new(Scope {
        label: "dec_pack_14",
        loopback_var: LOOPBACK_VAR,
        media: |h| routes::domain(h).is_some() || h == "cdn.jwplayer.com",
        plain_media: false,
    })?;
    let mut c = Crawler {
        site,
        api: &api,
        options,
        cancel,
        cookies: CookieJar::default(),
        items: Vec::new(),
        seen: HashSet::new(),
        title: None,
    };
    let result = c.dispatch(&u);
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    if c.items.is_empty() {
        result?;
        return Err(Error::Empty);
    }
    let items = c
        .items
        .into_iter()
        .map(|e| {
            if e.package.is_none() && e.subdir.is_none() {
                e.with_package(c.title.clone()).with_subdir(c.title.clone())
            } else {
                e
            }
        })
        .collect();
    Ok(Output::finish(c.title, items, options.max_items).with_partial(result.err()))
}
