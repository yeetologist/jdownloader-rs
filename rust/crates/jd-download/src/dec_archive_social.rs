use crate::{
    crawl::{Entry, Error, Options, Output, extract_href_urls, parse_http_url},
    hostweb::{
        Api, Method, Net, Page, Scope, Session,
        text::{decode, first, rx, url_name},
    },
    providers::on_domain,
};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use serde_json::Value;
use std::collections::HashSet;

mod archive;
mod art;
mod files;
mod photos;
mod social;
#[cfg(test)]
mod tests;

pub const LOOPBACK_VAR: &str = "JD_DEC_ARCHIVE_SOCIAL_ALLOW_LOOPBACK";
pub const ALL_DOMAINS: &[&str] = &[
    "500px.com",
    "archive.org",
    "artstation.com",
    "coomer.party",
    "coomer.st",
    "coomer.su",
    "deviantart.com",
    "fav.me",
    "flickr.com",
    "i.redd.it",
    "kemono.cr",
    "kemono.party",
    "kemono.su",
    "moddb.com",
    "nexusmods.com",
    "pawchive.pw",
    "pawchive.st",
    "reddit.com",
    "redditmedia.com",
    "sourceforge.net",
    "subdomain.archive.org",
    "v.redd.it",
    "web.archive.org",
];

fn allowed(host: &str) -> bool {
    ALL_DOMAINS.iter().any(|d| on_domain(host, d))
}

#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    let host = url.host_str()?;
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let domain = host.strip_prefix("www.").unwrap_or(host);
    let path = url.path().trim_end_matches('/');
    let site = match domain {
        "old.reddit.com" | "v.redd.it" => "reddit.com",
        "secure.flickr.com" => "flickr.com",
        _ if on_domain(host, "deviantart.com") => "deviantart.com",
        "kemono.su" | "kemono.party" => "kemono.cr",
        "coomer.su" | "coomer.party" => "coomer.st",
        "pawchive.st" => "pawchive.pw",
        _ if host.ends_with(".archive.org") && path == "/view_archive.php" => "archive.org",
        _ if rx!(r"^[a-z0-9-]+\.artstation\.com$").is_match(host) => "artstation.com",
        _ => ALL_DOMAINS.iter().copied().find(|&d| d == domain)?,
    };
    let portfolio =
        host.ends_with(".artstation.com") && (path.is_empty() || path.starts_with("/projects/"));
    let valid = match site {
        "web.archive.org" => rx!(r"^/web/\d+(?:(?:if|im|oe)_|\*)?/.+").is_match(path),
        "archive.org" if path == "/view_archive.php" => {
            host.ends_with(".archive.org") && query(url, "archive").is_some()
        },
        "archive.org" => {
            rx!(r"^/(?:details|download|embed|stream)/[^/]+").is_match(path)
                || path == "/search"
                && query(url, "query").is_some()
        },
        "reddit.com" if domain == "v.redd.it" => host == domain
                && rx!(r"^/[a-z0-9]+$").is_match(path),
        "reddit.com" => {
            rx!(r"^/(?:(?:r|user|u)/[\w.-]+(?:/.*)?|gallery/[a-z0-9]+)$").is_match(path)
        },
        "redditmedia.com" => rx!(r"^/mediaembed/[a-z0-9]+$").is_match(path),
        "sourceforge.net" => {
            rx!(r"^/projects/[^/]+/files(?:/.*)?$").is_match(path)
                || path == "/settings/mirror_choices"
                && query(url, "projectname").is_some()
                && query(url, "filename").is_some()
        },
        "moddb.com" => {
            rx!(r"^/(games|mods|engines|groups)/[\w+-]+(/(addons|downloads)(/page/\d+|/[\w-]+)?)?$").is_match(path)
        },
        "nexusmods.com" => {
            !path.starts_with("/contents") && rx!(r"^/[^/]+/mods/\d+$").is_match(path)
        },
        "artstation.com" if portfolio => {
            path.is_empty() || rx!(r"^/projects/[a-z0-9]+$").is_match(path)
        },
        "artstation.com" => {
            domain == site
                && rx!(r"^/((artist|artwork)/[^/]+|marketplace/p/[^/]+/[^/]+|[^/]+(/likes)?)$").is_match(path)
                && !rx!(r"^/(about|jobs|contests|blogs|users)").is_match(path)
        },
        "deviantart.com" => {
            !rx!(r"^/(core-membership|search|developers|join|users)$").is_match(path)
                && rx!(r"^/(([\w-]+/)?art/[\w-]+-\d+|[\w-]+(/gallery/(all|scraps|\d+/[\w-]+)|/favourites(/\d+/[\w-]+)?)?)$").is_match(path)
        },
        "fav.me" => rx!(r"^/[a-z0-9]+$").is_match(path),
        "flickr.com" => rx!(r"^/(photos|groups|gp)/.+").is_match(path),
        "500px.com" => rx!(r"^/p/[^/]+").is_match(path),
        "kemono.cr" | "coomer.st" | "pawchive.pw" => {
            rx!(r"^/[^/]+/user/[\w.-]+(/post/(p-)?[a-z0-9]+(/revision/\d+)?)?$").is_match(path)
        },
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
    let mut out = url.clone();
    out.set_scheme("https").ok()?;
    out.set_fragment(None);
    if site == "redditmedia.com" {
        out.set_host(Some("www.redditmedia.com")).ok()?;
    }
    if matches!(
        site,
        "kemono.cr" | "coomer.st" | "pawchive.pw" | "reddit.com"
    ) && url.host_str() != Some("v.redd.it")
    {
        out.set_host(Some(site)).ok()?;
    }
    if site == "artstation.com"
        && let Some(id) = url.path().strip_prefix("/projects/")
    {
        return Url::parse(&format!("https://www.artstation.com/artwork/{id}")).ok();
    }
    Some(out)
}

#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    let url = canonical(url)?;
    Some(format!(
        "{}://{}",
        url.host_str()?.trim_start_matches("www."),
        url[url::Position::BeforePath..].trim_start_matches('/')
    ))
}

pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output, Error> {
    let net = Net::new(Scope {
        label: "archive and social",
        loopback_var: LOOPBACK_VAR,
        media: allowed,
        plain_media: false,
    })?;
    run(url, options, cancel, &net)
}

fn run(url: &Url, options: &Options, cancel: &CancelToken, api: &dyn Api) -> Result<Output, Error> {
    let site = site_host(url).ok_or(Error::InvalidUrl)?;
    let source = canonical(url).ok_or(Error::InvalidUrl)?;
    let mut state = State {
        session: Session::new(api, Some(cancel), allowed),
        options,
        seen: HashSet::new(),
        pages: HashSet::new(),
        items: Vec::new(),
        package: None,
    };
    state.session.check()?;
    let parts: Vec<_> = source.path().trim_matches('/').split('/').collect();
    let result = match site {
        "archive.org" | "web.archive.org" => archive::crawl(&mut state, &source, &parts),
        "reddit.com" | "redditmedia.com" => social::reddit(&mut state, &source, &parts),
        "kemono.cr" | "coomer.st" | "pawchive.pw" => social::creator(&mut state, &source, &parts),
        "moddb.com" | "nexusmods.com" | "sourceforge.net" => {
            files::crawl(&mut state, &source, &parts, site)
        }
        "artstation.com" if url.path().starts_with("/projects/") => {
            state.add(Entry::new(source));
            Ok(())
        }
        "artstation.com" => art::station(&mut state, &source, &parts),
        "deviantart.com" | "fav.me" => art::deviant(&mut state, &source, &parts),
        "flickr.com" => photos::flickr(&mut state, &source, &parts),
        _ => photos::px(&mut state, &source, &parts),
    };
    state.session.check()?;
    if state.items.is_empty() {
        return Err(result.err().unwrap_or(Error::Empty));
    }
    Ok(Output::finish(state.package, state.items, options.max_items).with_partial(result.err()))
}

struct State<'a> {
    session: Session<'a, dyn Api + 'a>,
    options: &'a Options,
    pages: HashSet<Url>,
    seen: HashSet<Url>,
    items: Vec<Entry>,
    package: Option<String>,
}

impl State<'_> {
    fn full(&self) -> bool {
        self.items.len() >= self.options.max_items
    }

    fn location(&mut self, url: &Url, expected: &str) -> Result<Url, Error> {
        self.session.check()?;
        if !self.more() || !self.pages.insert(url.clone()) {
            return Err(Error::Empty);
        }
        let response = self
            .session
            .api
            .get(url, &http::HeaderMap::new(), None)
            .map_err(|_| Error::Network)?;
        if let Some(delay) = crate::retry::response_delay(&response) {
            return Err(Error::RateLimited(Some(std::time::Duration::from_secs(
                delay,
            ))));
        }
        let destination = crate::hostweb::redirect(response.status(), response.headers(), url)
            .ok_or(Error::NotFound)??;
        if destination.scheme() != "https"
            || site_host(&destination) != Some(expected)
            || destination == *url
        {
            return Err(Error::Protocol);
        }
        Ok(destination)
    }

    fn get(&mut self, url: &Url) -> Result<Page, Error> {
        if self.full()
            || self.pages.len() >= self.options.max_pages
            || !self.pages.insert(url.clone())
        {
            return Err(Error::Empty);
        }
        let page = self.session.page(Method::Get, url)?;
        match page.status {
            200..=299 => Ok(page),
            401 => Err(Error::AccountRequired),
            403 => Err(Error::Restricted),
            404 | 410 => Err(Error::NotFound),
            _ => Err(Error::Protocol),
        }
    }

    fn json(&mut self, url: &Url) -> Result<Value, Error> {
        let page = self.get(url)?;
        serde_json::from_str(&page.body).map_err(|_| Error::Protocol)
    }

    fn add(&mut self, mut e: Entry) {
        if !self.full() && self.seen.insert(e.url.clone()) {
            if e.package.is_none() {
                e = e.with_package(self.package.clone());
            }
            self.items.push(e);
        }
    }

    fn link(&mut self, base: &Url, raw: &str) {
        if let Some(url) = parse_http_url(raw, Some(base)) {
            self.add(Entry::new(url));
        }
    }

    fn more(&self) -> bool {
        !self.full() && self.pages.len() < self.options.max_pages
    }
}

fn query(url: &Url, key: &str) -> Option<String> {
    url.query_pairs()
        .find(|(k, v)| k == key && !v.is_empty())
        .map(|(_, v)| v.into_owned())
}

fn join(base: &Url, path: &str) -> Result<Url, Error> {
    base.join(path).map_err(|_| Error::InvalidUrl)
}

fn string(v: &Value) -> Option<String> {
    v.as_str()
        .map(decode)
        .or_else(|| v.as_u64().map(|n| n.to_string()))
}

fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}

fn rows(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn leaf(url: &Url) -> Option<String> {
    url_name(url.path_segments()?.next_back()?)
}
