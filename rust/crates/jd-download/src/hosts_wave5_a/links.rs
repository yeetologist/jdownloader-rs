use super::{Error, Url, first, on_domain, rx, validate};

pub const ALL_DOMAINS: &[&str] = &[
    "bdsmlr.com",
    "bestfile.io",
    "zippyshare.day",
    "edisk.cz",
    "edisk.sk",
    "edisk.eu",
    "n-tv.de",
    "dropnshare.me",
    "gxplayer.xyz",
    "tf1.fr",
    "sugarsync.com",
    "emuparadise.me",
    "old-games.com",
    "picdrop.com",
    "vexfile.com",
    "opensubtitles.org",
    "filehippo.com",
    "recu.me",
    "recurbate.me",
    "recurbate.com",
    "recurbate.xyz",
    "recurbate.cc",
    "webshare.cz",
];

fn primary(host: &str) -> Option<&'static str> {
    Some(match host {
        "edisk.sk" | "edisk.eu" => "edisk.cz",
        "recurbate.me" | "recurbate.com" | "recurbate.xyz" | "recurbate.cc" => "recu.me",
        _ => ALL_DOMAINS.iter().copied().find(|d| *d == host)?,
    })
}
pub(super) fn allowed(site: &str, h: &str) -> bool {
    ALL_DOMAINS
        .iter()
        .any(|d| primary(d) == Some(site) && on_domain(h, d))
        || match site {
            "emuparadise.me" => on_domain(h, "mprd.se"),
            "picdrop.com" => {
                on_domain(h, "picdrop.net")
                    || rx!(r"^picdrop[a-z0-9-]*\.s3[.-][a-z0-9-]+\.amazonaws\.com$").is_match(h)
            }
            "filehippo.com" => on_domain(h, "filehippo.net"),
            _ => false,
        }
}
pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub key: String,
    pub fid: String,
    pub original: Url,
}
fn domain(h: &str) -> Option<&'static str> {
    if h == "watch.gxplayer.xyz" {
        return Some("gxplayer.xyz");
    }
    if rx!(r"^(?:[a-z0-9]+\.)?webshare\.cz$").is_match(h) {
        return Some("webshare.cz");
    }
    primary(h.strip_prefix("www.").unwrap_or(h))
        .filter(|s| !matches!(*s, "gxplayer.xyz" | "bdsmlr.com"))
}
fn identity(site: &str, u: &Url) -> Option<String> {
    let p = u.path().trim_end_matches('/');
    let full = &u[url::Position::BeforePath..];
    let re = match site {
        "bestfile.io" | "zippyshare.day" => rx!(r"^/(?:[a-z]{2}/)?([a-z0-9]+)/file$"),
        "edisk.cz" => rx!(r"^/(?:[a-z]{2}/)?(?:stahni|download|stiahni)/([0-9]+)/.+\.html$"),
        "n-tv.de" => rx!(r"^/mediathek/(?:videos|sendungen|magazine)/([^/]+/[^/]+)\.html$"),
        "dropnshare.me" => {
            return first(rx!(r"^/\?d=([A-Z0-9]{10,})(?:&|#|$)"), full).map(str::to_owned);
        }
        "gxplayer.xyz" => {
            return first(rx!(r"^/watch\?v=([a-z0-9]{8})(?:&|#|$)"), full).map(str::to_owned);
        }
        "tf1.fr" => rx!(r"^/.+/videos/([a-z0-9_-]+)\.html$"),
        "sugarsync.com" => rx!(r"^/pf/(D[0-9_]+)$"),
        "emuparadise.me" => rx!(r"^/[^/]+/[^/]+/([0-9]+)-download(?:-[0-9]+)?$"),
        "old-games.com" => rx!(r"^/(?:getfile|getfree)/([0-9]+)$"),
        "picdrop.com" => {
            let c =
                rx!(r"^/[a-z0-9_-]+/([a-z0-9]+)\?file=([a-f0-9]{32})(?:&|#|$)").captures(full)?;
            return Some(format!("{}_{}", c.get(1)?.as_str(), c.get(2)?.as_str()));
        }
        "vexfile.com" => rx!(r"^/download/([a-z0-9]+)$"),
        "opensubtitles.org" => rx!(r"^/[a-z]{2}/subtitles/([0-9]+)(?:/[a-z0-9_-]+)?$"),
        "filehippo.com" => rx!(r"^/(?:[a-z]{2}/)?download_([a-z0-9_-]+)$"),
        "recu.me" if p == "/play.php" => {
            return first(rx!(r"^/play\.php\?video=([0-9]+)(?:&|#|$)"), full).map(str::to_owned);
        }
        "recu.me" => rx!(r"^/(?:[a-z0-9_-]+/)?video/([0-9]+)(?:/play)?$"),
        "webshare.cz" if p.is_empty() => {
            return first(rx!(r"^/(?:\?fhash=|#/file/)([a-z0-9]+)(?:[/&#]|$)"), full)
                .map(str::to_owned);
        }
        "webshare.cz" if !rx!(r"^/file/").is_match(p) => rx!(r"^/([a-z0-9]{10})$"),
        "webshare.cz" => rx!(r"^/file/([a-z0-9]+)(?:/[^/]+)?$"),
        _ => return None,
    };
    first(re, p).map(str::to_owned)
}
pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let original = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    let mut url = original.clone();
    let site = domain(url.host_str().ok_or(Error::InvalidUrl)?).ok_or(Error::InvalidUrl)?;
    if url.port().is_some() || !matches!(url.scheme(), "http" | "https") {
        return Err(Error::InvalidUrl);
    }
    url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    validate(site, &url)?;
    let fid = identity(site, &url).ok_or(Error::InvalidUrl)?;
    url.set_fragment(None);
    let canonical = match site {
        "edisk.cz" => Some(format!(
            "https://www.edisk.cz/download/{fid}/{}",
            url.path()
                .split_once(&format!("/{fid}/"))
                .ok_or(Error::InvalidUrl)?
                .1
        )),
        "old-games.com" => Some(format!("https://www.old-games.com/getfile/{fid}")),
        "opensubtitles.org" => Some(format!("https://www.opensubtitles.org/en/subtitles/{fid}")),
        "webshare.cz" => Some(format!("https://webshare.cz/file/{fid}/")),
        "recu.me" => Some(format!("https://recu.me/video/{fid}/play")),
        _ => None,
    };
    if let Some(s) = canonical {
        url = Url::parse(&s).map_err(|_| Error::InvalidUrl)?;
    }
    let key = match site {
        "tf1.fr" => original.to_string(),
        "emuparadise.me" => {
            let suffix = first(rx!(r"-download-([0-9]+)/?$"), url.path())
                .map(|s| format!("/file/{s}"))
                .unwrap_or_default();
            format!("{site}://rom/{fid}{suffix}")
        }
        _ => format!("{site}://{fid}"),
    };
    Ok(Link {
        site,
        url,
        key,
        fid,
        original,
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
