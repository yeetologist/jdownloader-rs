use super::{Url, first, on_domain, rx};

pub const ALL_DOMAINS: &[&str] = &[
    "playhydrax.com",
    "abyss.to",
    "abysscdn.com",
    "xtremestream.co",
    "xtremestream.xyz",
    "cumcams.cc",
    "porncide.online",
    "avxhm.se",
    "fastpic.org",
    "fastpic.ru",
    "fshare.vn",
    "mega.1280.com",
    "filesmonster.com",
    "filesmonsterdecrypted.com",
    "datoid.cz",
    "datoid.sk",
    "datoid.com",
    "pornoid.cz",
    "pornoid.sk",
    "anonfilesnew.com",
    "filefa.st",
    "anonymfile.com",
    "anonfiles.me",
    "chip.de",
    "chip.eu",
    "chip.asia",
    "vimm.net",
    "imagepond.net",
    "photos.google.com",
    "filecat.net",
];

pub(super) struct Link {
    pub host: &'static str,
    pub url: Url,
    pub id: String,
}

fn primary(domain: &str) -> Option<&'static str> {
    Some(match domain {
        "abyss.to" | "abysscdn.com" => "playhydrax.com",
        "xtremestream.xyz" => "xtremestream.co",
        "fastpic.ru" => "fastpic.org",
        "mega.1280.com" => "fshare.vn",
        "filesmonsterdecrypted.com" => "filesmonster.com",
        "datoid.sk" | "datoid.com" => "datoid.cz",
        "pornoid.sk" => "pornoid.cz",
        "anonymfile.com" | "anonfiles.me" => "filefa.st",
        "chip.asia" => "chip.eu",
        _ if crate::xfs::site_of_host(domain).is_some_and(|s| s.host == "filemoon.sx") => {
            "filemoon.sx"
        }
        _ => ALL_DOMAINS.iter().copied().find(|&h| h == domain)?,
    })
}

pub(super) fn pages(site: &str) -> fn(&str) -> bool {
    match site {
        "playhydrax.com" => |h| {
            ["playhydrax.com", "abyss.to", "abysscdn.com"]
                .iter()
                .any(|d| on_domain(h, d))
        },
        "xtremestream.co" => {
            |h| on_domain(h, "xtremestream.co") || on_domain(h, "xtremestream.xyz")
        }
        "filemoon.sx" => |h| h == "bysejikuar.com",
        "cumcams.cc" => |h| on_domain(h, "cumcams.cc"),
        "porncide.online" => |h| on_domain(h, "porncide.online"),
        "fastpic.org" => |h| on_domain(h, "fastpic.org") || on_domain(h, "fastpic.ru"),
        "fshare.vn" => |h| on_domain(h, "fshare.vn"),
        "filesmonster.com" => |h| on_domain(h, "filesmonster.com"),
        "datoid.cz" | "pornoid.cz" => |h| {
            [
                "datoid.cz",
                "datoid.sk",
                "datoid.com",
                "pornoid.cz",
                "pornoid.sk",
            ]
            .iter()
            .any(|d| on_domain(h, d))
        },
        "anonfilesnew.com" => |h| on_domain(h, "anonfilesnew.com"),
        "filefa.st" => |h| {
            ["filefa.st", "anonymfile.com", "anonfiles.me"]
                .iter()
                .any(|d| on_domain(h, d))
        },
        "chip.de" => |h| on_domain(h, "chip.de"),
        "chip.eu" => {
            |h| on_domain(h, "chip.eu") || on_domain(h, "chip.asia") || on_domain(h, "chip.de")
        }
        "vimm.net" => |h| on_domain(h, "vimm.net"),
        "imagepond.net" => |h| on_domain(h, "imagepond.net"),
        "photos.google.com" => |h| h == "photos.google.com",
        "filecat.net" => |h| on_domain(h, "filecat.net"),
        _ => |_| false,
    }
}

pub(super) fn allowed(site: &str, h: &str) -> bool {
    match site {
        "photos.google.com" => {
            on_domain(h, "googleusercontent.com") || on_domain(h, "googlevideo.com")
        }
        "filemoon.sx" => {
            crate::xfs::site_of_host("filemoon.sx").is_some_and(|s| crate::xfs::same_site(s, h))
        }
        _ => pages(site)(h),
    }
}

fn route(url: &Url) -> Option<&'static str> {
    let h = url.host_str()?;
    let (prefix, base) = h.split_once('.')?;
    if matches!(base, "xtremestream.co" | "xtremestream.xyz")
        && rx!(r"^[a-z0-9_]+$").is_match(prefix)
    {
        return Some("xtremestream.co");
    }
    if matches!(base, "chip.eu" | "chip.asia") && prefix == "download" {
        return Some("chip.eu");
    }
    if matches!(base, "fastpic.org" | "fastpic.ru") && rx!(r"^i[0-9]+$").is_match(prefix) {
        return Some("fastpic.org");
    }
    let domain = h.strip_prefix("www.").unwrap_or(h);
    let host = primary(domain)?;
    if matches!(host, "xtremestream.co" | "chip.eu" | "avxhm.se")
        || host == "photos.google.com" && h != host
    {
        return None;
    }
    Some(host)
}

fn fid<'a>(host: &str, url: &'a Url) -> Option<&'a str> {
    let path = url.path();
    let q = url.query().unwrap_or_default();
    match host {
        "playhydrax.com" if path == "/" => first(rx!(r"^v=([a-z0-9_-]+)(?:&|$)"), q),
        "xtremestream.co" if path == "/player/index.php" => {
            first(rx!(r"^data=([a-f0-9]{32})(?:&|$)"), q)
        }
        "filemoon.sx" => first(
            rx!(r"^/(?:dl|d|e|download)/([a-z0-9]{12})(?:/[^/]*)?$"),
            path,
        ),
        "cumcams.cc" => first(rx!(r"^/video/([0-9]+)(?:/play)?/?$"), path),
        "porncide.online" => first(rx!(r"^/video/([a-z0-9]+)/video/[^/]+/?$"), path),
        "fastpic.org" => first(rx!(r"^/(?:full)?view/(?:[^/]+/)*_?([^/<>]+)\.html$"), path)
            .or_else(|| {
                first(
                    rx!(r"^/big/[^/]+/[^/]+/[^/]+/_?([a-f0-9]{32}\.[a-z]+)$"),
                    path,
                )
            }),
        "fshare.vn" => first(rx!(r"^/file/([a-z0-9]+)/?$"), path),
        "filesmonster.com" if path == "/download.php" => first(rx!(r"^id=([a-z0-9_-]+)(?:&|$)"), q),
        "filesmonster.com" => first(rx!(r"^/(?:dl/([a-z0-9_-]+)/free/[^/]+/.+)$"), path)
            .or_else(|| first(rx!(r"^/player/v[0-9]+/video/([a-z0-9_-]+)$"), path)),
        "datoid.cz" | "pornoid.cz" => first(rx!(r"^/([a-z0-9]{2,})(?:/[^/]*)?$"), path),
        "anonfilesnew.com" | "filefa.st" => first(rx!(r"^/([a-z0-9_-]+)(?:/[^/]*)?$"), path),
        "chip.de" => first(
            rx!(r"^/download/[a-z0-9-]+/[a-z0-9_-]+_([a-f0-9-]+)\.html$"),
            path,
        )
        .or_else(|| first(rx!(r"^/[^/]+/[^/]+_([0-9]+)\.html$"), path)),
        "chip.eu" => first(rx!(r"^/[^/]{2}/[a-z0-9_-]+_([0-9]+)\.html$"), path),
        "vimm.net" => first(rx!(r"^/vault/([0-9]+)(?:/.*)?$"), path),
        "imagepond.net" => first(rx!(r"^/(?:i|image|videos?)/([a-z0-9_.-]+)/?$"), path),
        "photos.google.com" if rx!(r"^key=[a-z0-9_-]+(?:&|$)").is_match(q) => {
            first(rx!(r"^/share/[a-z0-9_-]+/photo/([a-z0-9_-]+)$"), path)
        }
        "filecat.net" => first(rx!(r"^/f/([a-z0-9_-]+)/?$"), path),
        _ => None,
    }
}

pub(super) fn parse(input: &Url) -> Option<Link> {
    if !matches!(input.scheme(), "https" | "http")
        || input.port().is_some()
        || !input.username().is_empty()
        || input.password().is_some()
    {
        return None;
    }
    let host = route(input)?;
    let id = fid(host, input)?.to_owned();
    let mut url = input.clone();
    url.set_scheme("https").ok()?;
    url.set_fragment(None);
    match host {
        "fshare.vn" | "filesmonster.com" => {
            url.set_host(Some(host)).ok()?;
            if url.path().starts_with("/player/") {
                url.set_path("/download.php");
                url.set_query(Some(&format!("id={id}")));
            }
        }
        "cumcams.cc" => url.set_path(&format!("/video/{id}/play")),
        "imagepond.net" if url.path().starts_with("/videos/") => {
            url.set_host(Some("www.imagepond.net")).ok()?;
            url.set_path(&format!("/i/{id}"));
        }
        _ => (),
    }
    Some(Link { host, url, id })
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
    let Link { host, id, url } = parse(url)?;
    Some(match host {
        "playhydrax.com" => format!("playhydrax://{id}"),
        "filecat.net" => id,
        "vimm.net" => format!("vimm_net://{id}/media_id/null/format_id/null"),
        "chip.de" if !url.path().starts_with("/download") => format!("chip.de://video/{id}"),
        "chip.de" | "chip.eu" => format!("{host}://application/{id}"),
        "filesmonster.com" if url.path().starts_with("/dl/") => format!("{host}:/{}", url.path()),
        _ => format!("{host}://{id}"),
    })
}
