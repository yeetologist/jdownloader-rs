use super::{Url, first, on_domain, rx};

pub const ALL_DOMAINS: &[&str] = &[
    "imgbb.com",
    "ibb.co",
    "i.ibb.co",
    "imagevenue.com",
    "artstation.com",
    "danbooru.donmai.us",
    "gelbooru.com",
    "rule34.us",
    "yande.re",
    "tbib.org",
    "booru.org",
    "safebooru.org",
    "vocaroo.com",
    "clyp.it",
    "bandcamp.com",
    "audiomack.com",
    "mixcloud.com",
    "newgrounds.com",
];

pub(super) struct Link {
    pub host: &'static str,
    pub fid: String,
    pub url: Url,
}

impl Link {
    pub fn id(&self) -> String {
        format!("{}://{}", self.host, self.fid)
    }
}

#[must_use]
pub fn is_file(url: &Url) -> bool {
    parse(url).is_some()
}
#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    Some(parse(url)?.url)
}
#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    Some(parse(url)?.host)
}
#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    Some(parse(url)?.id())
}

pub(super) fn clean(url: &Url) -> bool {
    url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url
            .host_str()
            .is_some_and(|h| h.split('.').all(|s| !s.is_empty()))
}

fn param(url: &Url, key: &str) -> Option<String> {
    let mut values = url.query_pairs().filter(|(k, _)| k == key);
    let value = values.next()?.1;
    (!value.is_empty() && values.next().is_none()).then(|| value.into_owned())
}

fn venue(url: &mut Url, sub: &str) -> Option<String> {
    let path = url.path();
    if matches!(sub, "" | "www") {
        if path == "/view/o/" {
            let file = param(url, "i")?;
            let server = param(url, "h")?;
            return Some(format!("{server}/{file}"));
        }
        let id = first(rx!(r"^/([a-z0-9]+)/?$"), path)?;
        return (!id.starts_with("GA")).then(|| id.to_owned());
    }
    let (file, server) = match sub {
        "cdn-images" => (
            first(
                rx!(r"^/[^/]+/[^/]+/[^/]+/([a-z0-9]+)[^/]*\.(?:png|jpe?g)$"),
                path,
            )?,
            None,
        ),
        "cdn-thumbs" => (
            first(rx!(r"^/[^/]+/[^/]+/[^/]+/([a-z0-9]+)_t\.jpg$"), path)?,
            None,
        ),
        "cdno-data" => {
            let c = rx!(r"^/html\.([^/]+)/upload[0-9]+/loc[0-9]+/([^/]+\.(?:png|jpe?g))$")
                .captures(path)?;
            (c.get(2)?.as_str(), Some(c.get(1)?.as_str()))
        }
        _ if rx!(r"^img[0-9]+$").is_match(sub) => {
            if path == "/img.php" {
                return Some(format!("{sub}/{}", param(url, "image")?));
            }
            (
                first(rx!(r"^/loc[0-9]+/th_([0-9][^/]+)$"), path)?,
                Some(sub),
            )
        }
        _ => return None,
    };
    let mut page = Url::parse("https://www.imagevenue.com/").ok()?;
    if let Some(server) = server {
        page.set_path("/view/o/");
        page.query_pairs_mut()
            .append_pair("i", file)
            .append_pair("h", server);
    } else {
        page.set_path(file);
    }
    *url = page;
    Some(parse(url)?.fid)
}

fn post(url: &Url, host: &str) -> Option<String> {
    if !url.path().ends_with("/index.php") {
        return None;
    }
    if host == "rule34.us" {
        if param(url, "r")? != "posts/view" {
            return None;
        }
    } else if param(url, "page")? != "post" || param(url, "s")? != "view" {
        return None;
    }
    let id = param(url, "id")?;
    id.bytes().all(|b| b.is_ascii_digit()).then_some(id)
}

pub(super) fn parse(input: &Url) -> Option<Link> {
    if !clean(input) || !matches!(input.scheme(), "http" | "https") {
        return None;
    }
    let domain = input.host_str()?;
    let mut host = ALL_DOMAINS
        .iter()
        .copied()
        .rev()
        .find(|d| on_domain(domain, d))?;
    let sub = domain.strip_suffix(host)?.trim_end_matches('.');
    let mut url = input.clone();
    url.set_scheme("https").ok()?;
    url.set_fragment(None);
    let path = input.path();
    let fid = match host {
        "imagevenue.com" => venue(&mut url, sub)?,
        "artstation.com"
            if !sub.is_empty()
                && rx!(r"^[a-z0-9.-]+$").is_match(sub)
                && path.starts_with("/p/assets/")
                && !path.ends_with('/') =>
        {
            format!("{domain}{path}")
        }
        "mixcloud.com"
            if (rx!(r"^stream[0-9]+$").is_match(sub)
                || (sub == "thumbnailer"
                    && path.starts_with("/unsafe/")
                    && input.scheme() == "https"))
                && !path.ends_with('/') =>
        {
            format!("{domain}{path}")
        }
        "bandcamp.com" if rx!(r"^[a-z0-9-]*$").is_match(sub) => format!(
            "{domain}/{}",
            first(rx!(r"^/track/([a-z0-9_-]+)/?$"), path)?
        ),
        "booru.org" | "tbib.org" | "safebooru.org" if rx!(r"^[a-z0-9_]*$").is_match(sub) => {
            post(input, host)?
        }
        _ if !matches!(sub, "" | "www") => return None,
        "ibb.co" | "i.ibb.co" | "imgbb.com" => {
            let id = first(rx!(r"^/([a-z0-9]+)(?:/.*)?$"), path)?;
            if id.starts_with("album") {
                return None;
            }
            if host == "i.ibb.co" && !rx!(r"\.(png|jpe?g|gif)$").is_match(path) {
                url = Url::parse(&format!("https://i.ibb.co/{id}/{id}.png")).ok()?;
            }
            host = "imgbb.com";
            id.to_owned()
        }
        "danbooru.donmai.us" => first(rx!(r"^/posts/([0-9]+)/?$"), path)?.to_owned(),
        "gelbooru.com" | "rule34.us" if path == "/index.php" => post(input, host)?,
        "yande.re" if sub.is_empty() => first(rx!(r"^/post/show/([0-9]+)/?$"), path)?.to_owned(),
        "vocaroo.com" | "clyp.it" => first(rx!(r"^/([a-z0-9]+)/?$"), path)?.to_owned(),
        "newgrounds.com" => {
            first(rx!(r"^/(?:portal/view|audio/listen)/([0-9]+)/?$"), path)?.to_owned()
        }
        "audiomack.com" => audiomack_path(path)?,
        _ => return None,
    };
    Some(Link { host, fid, url })
}

fn audiomack_path(path: &str) -> Option<String> {
    let pattern = rx!(concat!(
        r"^/((?:(?:api/music/url/)?song|(?:embed[0-9]-)?large)/[a-z0-9_-]+/[a-z0-9_-]+",
        r"|api/music/url/album/[a-z0-9_-]+/[a-z0-9_-]+/[0-9]+",
        r"|[a-z0-9_-]+/song/[a-z0-9_-]+)/?$"
    ));
    first(pattern, path).map(str::to_owned)
}
