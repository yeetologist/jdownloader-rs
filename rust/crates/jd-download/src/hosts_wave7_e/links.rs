use super::{Error, Url, first, on_domain, rx, validate};
pub const ALL_DOMAINS: &[&str] = &[
    "1x.com",
    "orgasm.com",
    "3adisk.com",
    "yousenditdecrypted.com",
    "hightail.com",
    "sendfile.su",
    "turkcealtyazi.org",
    "4players.de",
    "mathworks.com",
    "stern.de",
    "filebig.net",
    "uafile.com",
    "hornoxedecrypted.com",
    "hornoxe.com",
    "bild.de",
    "film.bild.de",
    "inbox.lv",
    "files.inbox.lv",
    "przeklej.org",
    "easypaste.org",
    "reverbnation.com",
];
pub(super) fn allowed(site: &str, h: &str) -> bool {
    on_domain(h, site)
        || match site {
            "film.bild.de" => on_domain(h, "bild.de"),
            "easypaste.org" => on_domain(h, "przeklej.org"),
            "mathworks.com" | "stern.de" => {
                matches!(h, "players.brightcove.net" | "edge.api.brightcove.com")
                    || ["brightcovecdn.com", "boltdns.net", "brightcove.net"]
                        .iter()
                        .any(|d| on_domain(h, d))
            }
            "reverbnation.com" => on_domain(h, "reverbnationcdn.com"),
            _ => false,
        }
}
pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub fid: String,
    pub key: String,
}
fn site(h: &str) -> Option<&'static str> {
    let bare = h.strip_prefix("www.").unwrap_or(h);
    match bare {
        "yousenditdecrypted.com" => Some("hightail.com"),
        "przeklej.org" => Some("easypaste.org"),
        "files.inbox.lv" => Some("inbox.lv"),
        "bild.de" => Some("film.bild.de"),
        _ if rx!(r"^(?:www|[a-z]{2})\.mathworks\.com$").is_match(h) => Some("mathworks.com"),
        _ if rx!(r"^[a-z0-9_]+\.hornoxe(?:decrypted)?\.com$").is_match(h) => Some("hornoxe.com"),
        "mathworks.com" | "hornoxe.com" | "hornoxedecrypted.com" | "inbox.lv" | "film.bild.de" => {
            None
        }
        _ => ALL_DOMAINS.iter().copied().find(|s| *s == bare),
    }
}
fn identity<'a>(site: &str, u: &'a Url) -> Option<&'a str> {
    let full = &u[url::Position::BeforePath..url::Position::AfterQuery];
    let re = match site {
        "1x.com" => rx!(r"^/photo/([0-9]+)$"),
        "orgasm.com" => {
            return first(
                rx!(r"^/movies(?:/recent/[a-z0-9_+%]+)?\?id=/video/([0-9]+)/$"),
                full,
            )
            .or_else(|| first(rx!(r"^/movies\?id=%2Fvideo%2F([0-9]+)%2F$"), full));
        }
        "3adisk.com" => rx!(r"^/down_([0-9]+)\.shtml$"),
        "hightail.com" => rx!(r"^/download/([a-z0-9]+)$"),
        "sendfile.su" | "uafile.com" => rx!(r"^/([0-9]+)$"),
        "turkcealtyazi.org" => rx!(r"^/sub/[0-9]+/([a-z0-9-]+)\.html$"),
        "4players.de" => {
            rx!(r"^/4players\.php/download_info/Downloads/Download/([0-9]+)/.*\.html$")
        }
        "mathworks.com" => rx!(r"^/videos/[a-z0-9-]+-([0-9]+)\.html$"),
        "stern.de" => {
            return first(rx!(r"^/action/[0-9]+/videoembed\?video=([0-9]+)$"), full)
                .or_else(|| first(rx!(r"^/(.*\.html)$"), u.path()));
        }
        "filebig.net" => rx!(r"^/files/([a-z0-9]+)$"),
        "hornoxe.com" => rx!(r"^/(?:.*/)?([^/]+)$"),
        "film.bild.de" => rx!(r"^/video/(.+)\.bild\.html$"),
        "inbox.lv" => rx!(r"^/(?:ticket|shared/file)/([a-f0-9]+)$"),
        "easypaste.org" => rx!(r"^/file/([a-z0-9]+)$"),
        "reverbnation.com" => rx!(r"^/[^/]+/song/([0-9]+)-[a-z0-9-]+$"),
        _ => return None,
    };
    first(re, u.path())
}
pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https") || url.port().is_some() {
        return Err(Error::InvalidUrl);
    }
    let h = url.host_str().ok_or(Error::InvalidUrl)?;
    let site = site(h).ok_or(Error::InvalidUrl)?;
    let host = h
        .replace("yousenditdecrypted.com", "hightail.com")
        .replace("hornoxedecrypted.com", "hornoxe.com")
        .replace("przeklej.org", "easypaste.org");
    url.set_host(Some(&host)).map_err(|_| Error::InvalidUrl)?;
    url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    url.set_fragment(None);
    validate(site, &url)?;
    let fid = identity(site, &url).ok_or(Error::InvalidUrl)?.to_owned();
    if site == "orgasm.com" {
        url = Url::parse(&format!("https://www.orgasm.com/movies?id=/video/{fid}/"))
            .map_err(|_| Error::InvalidUrl)?;
    }
    let key = match site {
        "1x.com" => format!("{site}/{fid}"),
        "4players.de" | "filebig.net" | "uafile.com" | "inbox.lv" | "reverbnation.com" => {
            format!("{site}://{fid}")
        }
        _ => url.to_string(),
    };
    Ok(Link {
        site,
        url,
        fid,
        key,
    })
}
#[must_use]
pub fn site_host(url: &str) -> Option<&'static str> {
    parse(url).ok().map(|l| l.site)
}
#[must_use]
pub fn is_file(url: &str) -> bool {
    site_host(url).is_some()
}
pub fn canonical(url: &str) -> Result<String, Error> {
    Ok(parse(url)?.url.into())
}
pub fn link_id(url: &str) -> Result<String, Error> {
    Ok(parse(url)?.key)
}
