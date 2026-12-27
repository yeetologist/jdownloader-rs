mod boards;
mod directory;
mod paste;
mod routes;
#[cfg(test)]
mod tests;

use crate::{
    crawl::{
        Entry, Error, Options, Output, dedupe_entries, extract_href_urls, extract_plaintext_urls,
        parse_http_url, referer_headers, sanitize_subdir,
    },
    hostweb::{
        Api, CookieJar, Net, Scope, read_text, redirect,
        text::{decode, first, rx, safe_component, size, url_name},
    },
    providers::on_domain,
};
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use reqwest::Url;
pub use routes::ALL_DOMAINS;
use routes::{Kind, classify, domain};
use serde_json::Value;
use std::collections::HashSet;
pub const LOOPBACK_VAR: &str = "JD_DEC_ENGINES_ALLOW_LOOPBACK";

fn valid(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}

#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    Some(classify(url)?.0)
}
#[must_use]
pub fn is_container(url: &Url) -> bool {
    canonical(url).is_some()
}
#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    if url.scheme() == "jd"
        && url.host_str() == Some("directoryindex")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
    {
        let inner = url[url::Position::BeforePath..].strip_prefix("//")?;
        return parse_http_url(inner, None).filter(valid);
    }
    let (d, k) = classify(url)?;
    let mut u = url.clone();
    u.set_fragment(None);
    if matches!(d, "pastebin.com" | "pastehill.com" | "ivpaste.com") {
        let id = url.as_str().split('#').next()?.rsplit(['/', '=']).next()?;
        let prefix = if d == "ivpaste.com" { "v/" } else { "" };
        return Url::parse(&format!("https://{d}/{prefix}{id}")).ok();
    }
    if matches!(d, "pasfox.com" | "pasfox.co") {
        u.set_host(Some("pasfox.co")).ok()?;
    }
    if matches!(d, "pasfox.com" | "pasfox.co" | "khsm.io") || k == Kind::Thread {
        u.set_scheme("https").ok()?;
    }
    if k == Kind::Board && !u.path().contains("/res/") {
        u = u.join("index.html").ok()?;
    }
    Some(u)
}
#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    let u = canonical(url)?;
    Some(format!(
        "{}://{}",
        u.host_str()?,
        u[url::Position::BeforePath..].trim_start_matches('/')
    ))
}

fn net(directory: bool) -> Result<Net, Error> {
    Ok(Net::new(Scope {
        label: "decrypter",
        loopback_var: LOOPBACK_VAR,
        media: if directory {
            |_| true
        } else {
            |host| domain(host).is_some()
        },
        plain_media: true,
    })?)
}
pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output, Error> {
    crawl_with_api(url, options, cancel, &net(url.scheme() == "jd")?)
}
pub fn crawl_http_directory_index(
    url: &Url,
    options: &Options,
    cancel: &CancelToken,
) -> Result<Output, Error> {
    if !valid(url) {
        return Err(Error::InvalidUrl);
    }
    run(url, Kind::Directory, options, cancel, &net(true)?)
}
fn crawl_with_api(
    url: &Url,
    options: &Options,
    cancel: &CancelToken,
    api: &dyn Api,
) -> Result<Output, Error> {
    let kind = if url.scheme() == "jd" {
        Kind::Directory
    } else {
        classify(url).ok_or(Error::InvalidUrl)?.1
    };
    run(
        &canonical(url).ok_or(Error::InvalidUrl)?,
        kind,
        options,
        cancel,
        api,
    )
}
fn run(
    url: &Url,
    kind: Kind,
    options: &Options,
    cancel: &CancelToken,
    api: &dyn Api,
) -> Result<Output, Error> {
    let mut ctx = Context {
        api,
        options,
        cancel,
        jar: CookieJar::default(),
    };
    ctx.check()?;
    if options.max_pages == 0 || options.max_items == 0 {
        return Err(Error::Empty);
    }
    let mut out = Output::default();
    let result = match kind {
        Kind::Board | Kind::Thread => boards::crawl(&mut ctx, url, kind, &mut out),
        Kind::Directory | Kind::Drive => directory::crawl(&mut ctx, url, kind, &mut out),
        Kind::Paste => paste::crawl(&mut ctx, url, &mut out),
        Kind::Redirect => redirects(&mut ctx, url, &mut out),
    };
    ctx.check()?;
    if let Err(e) = result {
        if out.items.is_empty() || e == Error::Cancelled {
            return Err(e);
        }
        out.partial = Some(e);
    }
    if out.items.is_empty() {
        return Err(Error::Empty);
    }
    for item in &mut out.items {
        item.package.clone_from(&out.package);
    }
    Ok(Output::finish(out.package, out.items, options.max_items).with_partial(out.partial))
}

struct Context<'a> {
    api: &'a dyn Api,
    options: &'a Options,
    cancel: &'a CancelToken,
    jar: CookieJar,
}
struct Page {
    url: Url,
    text: String,
    target: Option<Url>,
    file: Option<Entry>,
}
impl Context<'_> {
    fn check(&self) -> Result<(), Error> {
        if self.cancel.is_cancelled() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
    fn get(&mut self, url: &Url) -> Result<Page, Error> {
        self.fetch(url, None, None)
    }
    fn fetch(
        &mut self,
        start: &Url,
        referer: Option<&Url>,
        post: Option<(&'static str, String)>,
    ) -> Result<Page, Error> {
        let mut url = start.clone();
        let mut body = post;
        for _ in 0..6 {
            self.check()?;
            let mut headers = referer.map_or_else(HeaderMap::new, referer_headers);
            let cookie = self.jar.header_for(&url);
            if matches!(classify(&url), Some((_, Kind::Drive))) || body.is_some() {
                headers.insert(
                    "x-requested-with",
                    HeaderValue::from_static("XMLHttpRequest"),
                );
            }
            let response = if let Some((mime, data)) = body.take() {
                headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
                self.api.post(&url, &headers, data, cookie)
            } else {
                self.api.get(&url, &headers, cookie)
            }
            .map_err(|_| Error::Network)?;
            self.check()?;
            let status = response.status();
            let h = response.headers();
            self.jar.absorb(&url, h);
            if let Some(next) = redirect(status, h, &url) {
                let target = next?;
                if !valid(&target) {
                    return Err(Error::InvalidUrl);
                }
                if (!matches!(classify(start), Some((_, Kind::Redirect)))
                    || (url == *start && is_container(&target)))
                    && (target.origin() == start.origin()
                        || (target.host_str() == start.host_str() && target.scheme() == "https"))
                {
                    url = target;
                    continue;
                }
                return Ok(Page {
                    url,
                    text: String::new(),
                    target: Some(target),
                    file: None,
                });
            }
            match status.as_u16() {
                401 => return Err(Error::AccountRequired),
                403 => return Err(Error::Restricted),
                404 | 410 => return Err(Error::NotFound),
                429 => return Err(Error::RateLimited(None)),
                500 => return Err(Error::Protocol),
                501..=599 => return Err(Error::Network),
                _ if !status.is_success() => return Err(Error::Protocol),
                _ => {}
            }
            let file = direct(&url, h);
            let text = if file.is_none() {
                read_text(response)?
            } else {
                String::new()
            };
            return Ok(Page {
                url,
                text,
                target: None,
                file,
            });
        }
        Err(Error::Protocol)
    }
}
fn direct(url: &Url, h: &HeaderMap) -> Option<Entry> {
    let disposition = h
        .get(header::CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .map_or("", |s| s);
    let mime = h
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map_or("", |s| s);
    if !disposition.contains("attachment")
        && !rx!(r"^(application/(octet-stream|zip|pdf)|image/|audio/|video/)").is_match(mime)
    {
        return None;
    }
    let name = first(rx!(r#"filename="?([^";]+)"#), disposition)
        .and_then(safe_component)
        .or_else(|| url_name(url.path_segments()?.next_back()?));
    Some(
        Entry::new(url.clone()).with_name(name).with_size(
            h.get(header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok()?.parse().ok()),
        ),
    )
}

fn redirects(ctx: &mut Context<'_>, url: &Url, out: &mut Output) -> Result<(), Error> {
    let page = ctx.get(url)?;
    if site_host(url) == Some("khsm.io") {
        out.items.extend(
            extract_plaintext_urls(&page.text, None)
                .into_iter()
                .filter(|u| u.path().starts_with("/download/"))
                .map(Entry::new),
        );
    }
    let target = page.target.or_else(|| {
        let raw = first(rx!(r#"<iframe[^>]*\bsrc=["']([^"']+)"#), &page.text)
            .or_else(|| {
                first(
                    rx!(r#"<meta[^>]*\bcontent=["']\s*\d+;\s*url=([^"']+)"#),
                    &page.text,
                )
            })
            .or_else(|| {
                first(
                    rx!(r#"window\.location\.href\s*=\s*["']([^"']+)"#),
                    &page.text,
                )
            })?;
        parse_http_url(raw, Some(&page.url))
    });
    if let Some(mut u) = target {
        if u.host_str() == Some("bitly.com") && u.path() == "/a/warning" {
            u = u
                .query_pairs()
                .find(|(k, _)| k == "url")
                .and_then(|(_, v)| parse_http_url(&v, None))
                .ok_or(Error::Protocol)?;
        }
        if u != *url {
            out.items.push(Entry::new(u));
        }
    }
    Ok(())
}
