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

mod albums;
mod files;
mod html;
mod media;
mod routes;
#[cfg(test)]
mod tests;
pub use routes::{ALL_DOMAINS, canonical, is_container, link_id, site_host};

pub const LOOPBACK_VAR: &str = "JD_DEC_PACK_07_BASE_URL";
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
fn attribute_json(s: &str) -> Result<Value> {
    json(&decode(&s.replace("&quot;", "\"")))
}
fn field(v: &Value) -> Result<&str> {
    v.as_str().filter(|s| !s.is_empty()).ok_or(Error::Protocol)
}
fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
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
fn now() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

struct Page {
    url: Url,
    body: String,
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
        on_domain(h, self.site)
            || match self.site {
                "hotfil.es" | "hotfiles.eu" => {
                    on_domain(h, "hotfiles.eu") || on_domain(h, "hotfil.es")
                }
                "javhd.today" | "javhdz.today" => {
                    on_domain(h, "javhd.today") || on_domain(h, "javhdz.today")
                }
                "trollvids.com" | "iwara.ai" => h == "apiq.iwara.tv",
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
            if !u.host_str().is_some_and(|h| self.allowed(h))
                || u.port().is_some()
                || (u.scheme() != "https" && self.site != "imagecurl.com")
            {
                return Err(Error::Unsupported);
            }
            let cookie = self.cookies.header_for(&u);
            let res = if let Some(data) = post.take() {
                self.api.post(&u, headers, data, cookie)
            } else {
                self.api.get(&u, headers, cookie)
            }
            .map_err(|_| Error::Network)?;
            self.cookies.absorb(&u, res.headers());
            if let Some(target) = redirect(res.status(), res.headers(), &u) {
                let next = target?;
                if !matches!(next.scheme(), "http" | "https")
                    || !next.username().is_empty()
                    || next.password().is_some()
                {
                    return Err(Error::Protocol);
                }
                if follow && next.host_str().is_some_and(|h| self.allowed(h)) {
                    u = next;
                    continue;
                }
                return Ok(Page {
                    url: u,
                    location: Some(next),
                    body: String::new(),
                });
            }
            let status = res.status().as_u16();
            match status {
                404 | 410 => return Err(Error::NotFound),
                401 if self.site == "imageshack.com" && u.path().contains("/albums/") => {
                    return Err(Error::PasswordRequired);
                }
                401 => return Err(Error::AccountRequired),
                429 | 503 => {
                    let delay = res
                        .headers()
                        .get(header::RETRY_AFTER)
                        .and_then(|v| v.to_str().ok()?.trim().parse().ok())
                        .or_else(|| (self.site == "imagefap.com").then_some(300));
                    return Err(Error::RateLimited(
                        delay.map(std::time::Duration::from_secs),
                    ));
                }
                _ => {}
            }
            let body = read_text(res)?;
            if rx!(r#"pwd-verify-view|password_required|name=["'](?:folder_)?password["']"#)
                .is_match(&body)
            {
                return Err(Error::PasswordRequired);
            }
            if u.path().contains("rl_captcha.php")
                || u.path().contains("/human-verification")
                || rx!(r#"class=["'](?:g-recaptcha|cf-turnstile)|captcha_required"#).is_match(&body)
            {
                return Err(Error::CaptchaRequired);
            }
            if u.path().starts_with("/login") || body.contains("login_required") {
                return Err(Error::AccountRequired);
            }
            match status {
                403 | 451 => return Err(Error::Restricted),
                200..=299 => {
                    return Ok(Page {
                        url: u,
                        body,
                        location: None,
                    });
                }
                _ => return Err(Error::Protocol),
            }
        }
        Err(Error::Protocol)
    }
    fn get(&mut self, u: &Url) -> Result<Page> {
        let p = self.request(u, &HeaderMap::new(), None, true)?;
        if p.location.is_some() {
            return Err(Error::Unsupported);
        }
        Ok(p)
    }
    fn data(&mut self, u: &Url) -> Result<Value> {
        json(&self.get(u)?.body)
    }
    fn dispatch(&mut self, u: &Url) -> Result<()> {
        match self.site {
            "icerbox.com" => self.icer(u),
            "icloud.com" => self.icloud(u),
            "imageshack.com" => self.shack(u),
            "huaban.com" => self.huaban(u),
            "iwara.tv" | "iwara.ai" | "trollvids.com" => self.iwara(u),
            "player.imcontent.me" => self.imcontent(u),
            "imagefap.com" => self.imagefap(u),
            "jianguoyun.com" => self.jianguoyun(u),
            "hornoxe.com" => self.hornoxe(u),
            "hotfil.es" | "hotfiles.eu" => self.hotfiles(u),
            "is.gd" => self.short(u),
            "hypem.com" if u.path().starts_with("/go/") => self.short(u),
            "hqmaturetube.com" if u.path() == "/go" => self.short(u),
            "ign.com" if u.path().ends_with("/video/embed") => self.short(u),
            _ if u.path().eq_ignore_ascii_case("/watch") && u.query().is_some() => {
                let id = u
                    .query()
                    .and_then(|q| q.get(2..))
                    .ok_or(Error::InvalidUrl)?;
                if matches!(self.site, "hooktube.com" | "cinemaphile.com") && id.len() != 11 {
                    return Err(Error::NotFound);
                }
                self.add(&format!("https://www.youtube.com/watch?v={id}"))
            }
            _ => {
                let mut p = self.get(u)?;
                if matches!(self.site, "in91vip.win" | "lnk2.cc")
                    && !p.url.as_str().ends_with(leaf(u))
                    && u.path().starts_with("/go/")
                {
                    p = self.get(&join(u, &format!("/{}", leaf(u)))?)?;
                }
                match self.site {
                    "in91vip.win" | "lnk2.cc" if !p.url.as_str().contains(leaf(u)) => {
                        Err(Error::NotFound)
                    }
                    "hotpornfile.org" | "in91vip.win" | "lnk2.cc" => Err(Error::CaptchaRequired),
                    "hypem.com" => self.hypem(&p),
                    "ign.com" => self.ign(&p),
                    "hqmaturetube.com" => self.hq(&p),
                    "infidrive.net" => self.infidrive(&p),
                    "imagenetz.de" => self.imagenetz(&p),
                    "imaglr.com" => self.imaglr(&p),
                    "imagecurl.com" | "girlswithmuscle.com" => self.image(&p),
                    "javcl.com" => self.javcl(&p),
                    "javfree.sh" => self.javfree(&p),
                    "javhd.com" => self.javhd(&p),
                    "javhd.today" | "javhdz.today" => self.today(&p),
                    _ => Err(Error::Unsupported),
                }
            }
        }
    }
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
        label: "dec_pack_07",
        loopback_var: LOOPBACK_VAR,
        media: |h| ALL_DOMAINS.iter().any(|d| on_domain(h, d)),
        plain_media: site == "imagecurl.com",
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
            if e.package.is_none() {
                e.with_package(c.title.clone()).with_subdir(c.title.clone())
            } else {
                e
            }
        })
        .collect();
    Ok(Output::finish(c.title, items, options.max_items).with_partial(result.err()))
}
