use super::{
    Url,
    domains::{DJ, PEER, PORTAL, SITES, TV},
    rx,
};

pub(super) fn domain(host: &str) -> Option<&'static str> {
    for group in [PEER, TV, PORTAL, DJ, SITES] {
        if let Ok(i) = group.binary_search(&host) {
            return group.get(i).copied();
        }
    }
    None
}

fn dj(site: &str, prefix: &str, path: &str) -> bool {
    match site {
        "pdj.cc" => matches!(prefix, "" | "www") && rx!(r"^/\w+$").is_match(path),
        "xml.promodj.com" | "xml.maases.com" => {
            prefix.is_empty() && rx!(r"^/audio/\d+\.json$").is_match(path)
        }
        _ => {
            let tail = if matches!(prefix, "" | "www") {
                first_tail(path)
            } else {
                path
            };
            rx!(r"^/(?:foto/(?:all|\d+)(?:/\d+(?:\.html)?)?/?(?:#(?:foto|full|list|biglist|middlelist)\d+)?|(?:acapellas|groups|mixes|podcasts|promos|radioshows|realtones|remixes|samples|tracks|videos)/\d+|prelisten/\d+/.+|prelisten_m3u/\d+/\w+\.m3u|(?:download|source)/\d+/.*)$").is_match(tail)
        }
    }
}
fn first_tail(path: &str) -> &str {
    super::first(rx!(r"^/[\w.-]+(/(?:foto|acapellas|groups|mixes|podcasts|promos|radioshows|realtones|remixes|samples|tracks|videos|prelisten|prelisten_m3u|download|source)/.*)$"),path).unwrap_or(path)
}
fn accepts(site: &str, prefix: &str, p: &str) -> bool {
    let normal = matches!(prefix, "" | "www");
    match site {
        "otaku-attitude.net" if prefix == "forum" => {
            rx!(r"^/video/view/[a-z0-9-]+/.*$").is_match(p)
        }
        "pluralsight.com" => matches!(prefix, "www" | "app") && p.len() > 1,
        "porn3dx.com" => {
            rx!(r"^[a-z0-9]*$").is_match(prefix) && rx!(r"^/post/\d+(?:/[a-z0-9_-]+)?$").is_match(p)
        }
        "porn.com" => {
            rx!(r"^\w*$").is_match(prefix)
                && rx!(r"^/(?:videos/(?:embed/)?[a-z0-9-]*-\d+|out/[a-z]/[^/]+/[a-z0-9_/+=%-]+)$")
                    .is_match(p)
        }
        "pornroleplay.org" => {
            rx!(r"^\w*$").is_match(prefix) && rx!(r"^/\d+-[a-z0-9_-]+\.html$").is_match(p)
        }
        "anonymizer.link" | "prialepaste.com" => {
            rx!(r"^[\w.]*$").is_match(prefix)
                && rx!(r"^/(?:f[a-z]?\.php#[a-z0-9+/=-]+|p/[a-z0-9]{8})$").is_match(p)
        }
        _ if DJ.contains(&site) => dj(site, prefix, p),
        _ if PORTAL.contains(&site) => {
            (prefix == "site-ma"
                && rx!(r"^/(?:gallery|trailer|scene|series)/\d+(?:/[a-z0-9-]+)?$").is_match(p))
                || (normal && rx!(r"^/(?:scene|series|video)/\d+(?:/[a-z0-9-]+)?$").is_match(p))
        }
        _ if !normal => false,
        "otaku-attitude.net" => rx!(r"^/[a-z0-9-]+\.html$").is_match(p),
        "otrkeyfinder.com" => rx!(r"^/[a-z]{2}/go-to-mirror\?otrkey=.+$").is_match(p),
        "parisanime.com" => rx!(r"^/video/[a-z0-9]+$").is_match(p),
        "pietsmiet.de" => rx!(r"^/videos/\d+$").is_match(p),
        "playeur.com" => rx!(r"^/v/[a-z0-9-]+$").is_match(p),
        "pony.fm" => rx!(r"^/(?:albums|tracks|playlist)/\d+(?:-[a-z0-9-]+)?$").is_match(p),
        "porn4k.to" | "xxx-blog.to" => {
            !rx!(r"^/wp-content").is_match(p) && rx!(r"^/[a-z0-9-]+$").is_match(p)
        }
        "bestporncomix.com" | "porncomix.info" | "porncomix.online"
            if p.starts_with("/gallery/") =>
        {
            rx!(r"^/gallery/[a-z0-9-]+/?$").is_match(p)
        }
        "porncomix.online" | "comixzilla.com" | "ilikecomix.io" => {
            rx!(r"^/comic/[\w-]+/[\w-]+/?$").is_match(p)
        }
        "porncomixone.net" => rx!(r"^/comic/[a-z0-9-]+$").is_match(p),
        "gedecomix.com" | "porncomixinfo.com" | "porncomixinfo.net" | "binalbro.com" => {
            rx!(r"^/(?:chapter|porncomic)/[\w-]+(?:/[\w/-]*)?$").is_match(p)
        }
        "prettynubiles.com" => rx!(r"^/galleries/[a-z0-9-]+\.html$").is_match(p),
        "prnt.sc" => {
            !rx!(r"^/(?:gallery|mailto|manifest)").is_match(p) && rx!(r"^/[a-z0-9]+$").is_match(p)
        }
        _ if site.starts_with("primewire.") && SITES.contains(&site) => {
            rx!(r"^/links/gos/[a-z0-9-]+$").is_match(p)
        }
        _ if TV.contains(&site) => p.len() > 1,
        _ => PEER.binary_search(&site).is_ok() && rx!(r"^/(?:a|c)/[^/]+/videos$").is_match(p),
    }
}
#[must_use]
pub fn site_host(u: &Url) -> Option<&'static str> {
    if !matches!(u.scheme(), "https" | "http")
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return None;
    }
    let host = u.host_str()?;
    let mut candidate = host;
    loop {
        if let Some(site) = domain(candidate) {
            let prefix = host.strip_suffix(site)?.trim_end_matches('.');
            if accepts(site, prefix, &u[url::Position::BeforePath..]) {
                return Some(site);
            }
        }
        candidate = candidate.split_once('.')?.1;
    }
}
#[must_use]
pub fn is_container(u: &Url) -> bool {
    site_host(u).is_some()
}
#[must_use]
pub fn canonical(u: &Url) -> Option<Url> {
    let site = site_host(u)?;
    let mut out = u.clone();
    out.set_scheme("https").ok()?;
    let target = match site {
        "xxx-blog.to" => "porn4k.to",
        "porncomix.info" | "porncomix.online" if u.path().starts_with("/gallery/") => {
            "bestporncomix.com"
        }
        "ilikecomix.io" => "porncomix.online",
        "porncomixinfo.com" => "gedecomix.com",
        _ => return Some(out),
    };
    out.set_host(Some(target)).ok()?;
    Some(out)
}
#[must_use]
pub fn link_id(u: &Url) -> Option<String> {
    canonical(u).map(Into::into)
}
