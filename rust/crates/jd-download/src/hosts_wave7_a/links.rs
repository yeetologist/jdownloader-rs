use super::{Error, Url, first, on_domain, rx};

pub const ALL_DOMAINS: &[&str] = &[
    "sta.sh",
    "romsgames.net",
    "thisav.com",
    "hdsex.org",
    "hdsex2.com",
    "games.reveur.de",
    "doci.pl",
    "megagames.com",
    "animeout.xyz",
    "animeout.com",
    "icloud.com",
    "iclouddecrypted.com",
    "modthesims.info",
    "modthesims.com",
    "modthesims2.info",
    "modthesims2.com",
    "vdisk.cn",
    "gamemaps.com",
    "uploads.ru",
    "soundsnap.com",
    "multcloud.com",
    "zophar.net",
];

pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub fid: String,
    pub key: String,
}

fn primary(domain: &'static str) -> &'static str {
    match domain {
        "animeout.com" => "animeout.xyz",
        "modthesims.com" | "modthesims2.com" | "modthesims2.info" => "modthesims.info",
        "iclouddecrypted.com" => "icloud.com",
        _ => domain,
    }
}
pub(super) fn allowed(site: &str, h: &str) -> bool {
    ALL_DOMAINS
        .iter()
        .any(|d| *d != "iclouddecrypted.com" && primary(d) == site && on_domain(h, d))
        || match site {
            "sta.sh" => ["deviantart.com", "deviantart.net", "wixmp.com"]
                .iter()
                .any(|s| on_domain(h, s)),
            "icloud.com" => on_domain(h, "icloud-content.com"),
            _ => false,
        }
}
fn domain(h: &str) -> Option<&'static str> {
    let d = ALL_DOMAINS.iter().copied().find(|d| on_domain(h, d))?;
    let prefix = h.strip_suffix(d)?;
    let valid = match d {
        "icloud.com" => false,
        "iclouddecrypted.com" => prefix.is_empty(),
        "zophar.net" => prefix == "www.",
        "animeout.xyz" | "animeout.com" => rx!(r"^(?:[a-z0-9-]+\.)?$").is_match(prefix),
        "hdsex.org" | "hdsex2.com" => rx!(r"^(?:(?:www|[a-z]{2})\.)?$").is_match(prefix),
        "vdisk.cn" => rx!(r"^(?:www\.)?(?:[a-z0-9]+\.)?$").is_match(prefix),
        _ if primary(d) == "modthesims.info" => rx!(r"^(?:\w+\.)?$").is_match(prefix),
        _ => matches!(prefix, "" | "www."),
    };
    valid.then(|| primary(d))
}
fn identity<'a>(site: &str, url: &'a Url) -> Option<&'a str> {
    let path = &url[url::Position::BeforePath..url::Position::AfterQuery];
    let pattern = match site {
        "sta.sh" => rx!(r"(?-i)^/(?:zip/)?([a-z0-9]+)$"),
        "romsgames.net" => rx!(r"(?-i)^/(?:download/)?([a-z0-9-]+)/?$"),
        "thisav.com" => rx!(r"^/video/([0-9]+)/$"),
        "hdsex.org" | "hdsex2.com" => rx!(r"^/(?:video|embed)/([0-9]+)$"),
        "games.reveur.de" => rx!(r"^/(?:en|de)/([a-z0-9_/-]+)\.html$"),
        "doci.pl" => rx!(r"^/([^?&]+)$"),
        "megagames.com" if path.starts_with("/download/") => rx!(r"^/download/([0-9]+/[0-9]+)$"),
        "megagames.com" => rx!(r"(?-i)^/(?:mods|fixes|videos|trainers)/([a-z0-9-]+)$"),
        "animeout.xyz" => rx!(r"^/series/(.+)$"),
        "icloud.com" => rx!(r"(?-i)^/([A-Z0-9-]+_[a-f0-9]{42})$"),
        "modthesims.info" => rx!(r"^/getfile\.php\?file=([0-9]+).*?$"),
        "vdisk.cn" => rx!(r"(?-i)^/(down/index/[A-Z0-9]+|[a-zA-Z0-9]+/.*?\.html)$"),
        "gamemaps.com" => rx!(r"^/(?:details/|mirrors/|mirrors/mirror/(?:[0-9]+/)?)([0-9]+)$"),
        "uploads.ru" => rx!(r"(?-i)^/(?:\?v=)?([A-Za-z0-9]+\.[a-z]{3,4})$"),
        "soundsnap.com" => rx!(r"^/node/([0-9]+)$"),
        "multcloud.com" => rx!(r"(?-i)^/(?:download/([A-Z0-9-]+)|action/share!downloadShare\?.+)$"),
        "zophar.net" => rx!(r"^/download_file/([0-9]+)$"),
        _ => return None,
    };
    if site == "multcloud.com" && path.starts_with("/action/") && pattern.is_match(path) {
        return Some("download");
    }
    first(pattern, path)
}

pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let legacy = raw
        .strip_prefix("docidecrypted://")
        .map(|value| format!("https://{value}"));
    let mut url = Url::parse(legacy.as_deref().unwrap_or(raw)).map_err(|_| Error::InvalidUrl)?;
    let site = domain(url.host_str().ok_or(Error::InvalidUrl)?).ok_or(Error::InvalidUrl)?;
    if legacy.is_some() && site != "doci.pl" {
        return Err(Error::InvalidUrl);
    }
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || (matches!(site, "vdisk.cn" | "uploads.ru" | "icloud.com") && url.scheme() != "http")
    {
        return Err(Error::InvalidUrl);
    }
    let fid = identity(site, &url).ok_or(Error::InvalidUrl)?.to_owned();
    if site == "multcloud.com" {
        url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    }
    let key = match site {
        "sta.sh" if url.path().starts_with("/zip/") => "sta.sh://zip/".to_owned(),
        "megagames.com" | "romsgames.net" | "soundsnap.com" | "thisav.com" | "zophar.net"
        | "hdsex.org" | "hdsex2.com" | "gamemaps.com" => {
            format!("{site}://{}", fid.replace('/', "_"))
        }
        "modthesims.info" => {
            let host = url.host_str().ok_or(Error::InvalidUrl)?;
            let domain = ALL_DOMAINS
                .iter()
                .find(|d| on_domain(host, d))
                .ok_or(Error::InvalidUrl)?;
            let canonical_host = format!(
                "{}{site}",
                host.strip_suffix(*domain).ok_or(Error::InvalidUrl)?
            );
            url.set_host(Some(&canonical_host))
                .map_err(|_| Error::InvalidUrl)?;
            let v = url
                .query_pairs()
                .find(|(k, _)| k == "v")
                .map_or_else(|| "null".to_owned(), |(_, v)| v.into_owned());
            format!("modthesims://{fid}_{v}")
        }
        _ => url.to_string(),
    };
    if matches!(site, "hdsex.org" | "hdsex2.com") {
        url = Url::parse(&format!("https://{site}/video/{fid}")).map_err(|_| Error::InvalidUrl)?;
    }
    Ok(Link {
        site,
        url,
        fid,
        key,
    })
}
#[must_use]
pub fn is_file(url: &str) -> bool {
    parse(url).is_ok()
}
pub fn canonical(url: &str) -> Result<String, Error> {
    Ok(parse(url)?.url.to_string())
}
pub fn link_id(url: &str) -> Result<String, Error> {
    Ok(parse(url)?.key)
}
#[must_use]
pub fn site_host(url: &str) -> Option<&'static str> {
    parse(url).ok().map(|l| l.site)
}
