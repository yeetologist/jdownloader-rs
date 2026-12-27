use super::{Error, Url, first, on_domain, rx, validate};
pub const ALL_DOMAINS: &[&str] = &[
    "wunschgutschein.de",
    "wunschgutschein.at",
    "groovesharing.com",
    "groovestreams.com",
    "01files.me",
    "tv.nrk.no",
    "2bay.org",
    "byt.su",
    "fil.su",
    "xyou.com",
    "welt.de",
    "livestream.com",
    "vvvvid.it",
    "vvvviddecrypted.it",
    "7tv.de",
    "7tvdecrypted.de",
    "dufile.com",
    "cliphunter.com",
    "cliphunterdecrypted.com",
    "load.to",
    "imgs.aventertainments.com",
    "aventertainments.com",
    "dl.free.fr",
    "pornone.com",
    "vporn.com",
    "winporn.com",
    "proporn.com",
    "vivatube.com",
    "tubeon.com",
    "viptube.com",
    "hd21.com",
    "iceporn.com",
    "nuvid.com",
    "yeptube.com",
    "prosieben.de",
    "prosieben.at",
    "prosieben.ch",
    "prosiebenmaxx.de",
    "prosiebenmaxx.at",
    "prosiebenmaxx.ch",
    "the-voice-of-germany.de",
    "the-voice-of-germany.at",
    "the-voice-of-germany.ch",
    "kabeleins.de",
    "kabeleins.at",
    "kabeleins.ch",
    "sat1.de",
    "sat1.at",
    "sat1.ch",
    "sat1gold.de",
    "sat1gold.at",
    "sat1gold.ch",
    "sixx.de",
    "sixx.at",
    "sixx.ch",
    "kabeleinsdoku.de",
    "kabeleinsdoku.at",
    "kabeleinsdoku.ch",
];
pub(super) const SCRIPT: &[&str] = &[
    "winporn.com",
    "proporn.com",
    "vivatube.com",
    "tubeon.com",
    "viptube.com",
    "hd21.com",
    "iceporn.com",
    "nuvid.com",
    "yeptube.com",
];
const REGIONAL: &[&str] = &[
    "prosieben.de",
    "prosieben.at",
    "prosieben.ch",
    "prosiebenmaxx.de",
    "prosiebenmaxx.at",
    "prosiebenmaxx.ch",
    "the-voice-of-germany.de",
    "the-voice-of-germany.at",
    "the-voice-of-germany.ch",
    "kabeleins.de",
    "kabeleins.at",
    "kabeleins.ch",
    "sat1.de",
    "sat1.at",
    "sat1.ch",
    "sat1gold.de",
    "sat1gold.at",
    "sat1gold.ch",
    "sixx.de",
    "sixx.at",
    "sixx.ch",
    "kabeleinsdoku.de",
    "kabeleinsdoku.at",
    "kabeleinsdoku.ch",
];
pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub fid: String,
    pub key: String,
}
pub(super) fn allowed(site: &str, h: &str) -> bool {
    on_domain(h, site)
        || match site {
            "7tv.de" => REGIONAL.iter().any(|d| on_domain(h, d)) || h == "7tvdecrypted.de",
            "vvvvid.it" => h == "vvvviddecrypted.it",
            "cliphunter.com" => h == "cliphunterdecrypted.com",
            "groovesharing.com" => on_domain(h, "01files.me") || on_domain(h, "groovestreams.com"),
            "2bay.org" | "byt.su" | "fil.su" => ["2bay.org", "byt.su", "fil.su"]
                .iter()
                .any(|d| on_domain(h, d)),
            "tv.nrk.no" => h == "psapi.nrk.no",
            "welt.de" => h == "weltn24sfthumb-a.akamaihd.net",
            "livestream.com" => on_domain(h, "livestreamcdn.com"),
            "imgs.aventertainments.com" => on_domain(h, "aventertainments.com"),
            "pornone.com" => on_domain(h, "vporn.com"),
            _ => false,
        }
}
fn domain(h: &str) -> Option<&'static str> {
    let bare = h.strip_prefix("www.").unwrap_or(h);
    Some(match h {
        "members.xyou.com" => "xyou.com",
        "api.wunschgutschein.de" => "wunschgutschein.de",
        "api.wunschgutschein.at" => "wunschgutschein.at",
        "7tvdecrypted.de" => "7tv.de",
        "vvvviddecrypted.it" => "vvvvid.it",
        "cliphunterdecrypted.com" => "cliphunter.com",
        _ if rx!(r"^imgs[0-9]*\.aventertainments\.com$").is_match(h) => "imgs.aventertainments.com",
        _ if rx!(r"^ppvclips[0-9]+\.aventertainments\.com$").is_match(h) => "aventertainments.com",
        _ if REGIONAL.contains(&bare) => "7tv.de",
        _ => match bare {
            "groovestreams.com" | "01files.me" => "groovesharing.com",
            "vporn.com" => "pornone.com",
            "7tvdecrypted.de"
            | "vvvviddecrypted.it"
            | "cliphunterdecrypted.com"
            | "imgs.aventertainments.com" => return None,
            _ => ALL_DOMAINS.iter().copied().find(|d| *d == bare)?,
        },
    })
}
fn identity<'a>(site: &str, url: &'a Url) -> Option<&'a str> {
    let p = url.path();
    let h = url.host_str()?;
    let full = &url[url::Position::BeforePath..url::Position::AfterQuery];
    let re = match site {
        "wunschgutschein.de" | "wunschgutschein.at" => {
            rx!(r"^/v2/redeem/merchant-code/pdf/([a-f0-9]{32})/[0-9]+$")
        }
        "groovesharing.com" => return first(rx!(r"^/\?d=([a-z0-9]+)(?:&.*)?$"), full),
        "tv.nrk.no" => {
            rx!(r"^/serie/([a-z0-9-]+)(?:/[a-z]{4}[0-9]{8})?/sesong[-/][0-9]+/episode[-/][0-9]+$")
        }
        "2bay.org" | "byt.su" | "fil.su" => {
            return first(
                rx!(r"^/(db/[0-9]+/files/[^/]+|[?/]?[a-f0-9]{4,}|v/[a-z0-9]+)$"),
                full,
            );
        }
        "xyou.com" => rx!(r"^/[a-z]{2}/s[0-9]+/episode/([0-9]+)$"),
        "welt.de" => rx!(r"^/[^/]+/(?:video|sendung)(?:[0-9]+|[a-f0-9]{24})/([a-z0-9-]+)\.html$"),
        "livestream.com" => rx!(r"^/.+/videos/([0-9]+)$"),
        "vvvvid.it" if h != "vvvviddecrypted.it" => {
            if p != "/" {
                return None;
            }
            return first(
                rx!(r"^!show/([0-9]+)/[a-z0-9-]+(?:/[0-9]+/[0-9]+)?$"),
                url.fragment()?,
            );
        }
        "7tv.de" if REGIONAL.contains(&h.trim_start_matches("www.")) => rx!(r"^/(.+)$"),
        "cliphunter.com" if h != "cliphunterdecrypted.com" => {
            rx!(r"^/videos/([0-9]+)/[a-z0-9-]+/?$")
        }
        "vvvvid.it" | "7tv.de" | "cliphunter.com" => rx!(r"^/([0-9]+)$"),
        "dufile.com" => rx!(r"^/(?:down|file)/([a-z0-9]+)\.html$"),
        "load.to" => rx!(r"^/([a-z0-9]+)/$"),
        "imgs.aventertainments.com" => rx!(r"^/(?:.*/)?([^/]+)$"),
        "aventertainments.com" if h.starts_with("ppvclips") => rx!(r"^/(?:.*/)?([^/]+)\.m3u[89]$"),
        "aventertainments.com" => {
            return first(rx!(r"^/ppv/new_detail\.aspx\?ProID=([0-9]+)"), full)
                .or_else(|| first(rx!(r"^/(?:ppv/Download\.aspx\?(.+))$"), full))
                .or_else(|| first(rx!(r"^/newdlsample\.aspx.+?([^/?=&]+\.mp4)$"), full));
        }
        "dl.free.fr" => return first(rx!(r"^/(?:getfile\.pl\?file=/)?([a-z0-9_]+)/?$"), full),
        "pornone.com" => rx!(r"^/.*/([0-9]+)/?$"),
        _ if SCRIPT.contains(&site) => {
            return first(rx!(r"^/embed/([0-9]+)/?$"), p)
                .or_else(|| first(rx!(r"^/(?:[a-z]{2}/)?video/([0-9]+)(?:/[a-z0-9-]+)?/?$"), p));
        }
        _ => return None,
    };
    first(re, p)
}
pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(Error::InvalidUrl);
    }
    let host = url.host_str().ok_or(Error::InvalidUrl)?;
    let site = domain(host).ok_or(Error::InvalidUrl)?;
    let fid = identity(site, &url).ok_or(Error::InvalidUrl)?.to_owned();
    if host.ends_with("groovestreams.com") {
        let corrected = host.replace("groovestreams.com", site);
        url.set_host(Some(&corrected))
            .map_err(|_| Error::InvalidUrl)?;
    } else if site == "dufile.com" {
        url.set_path(&format!("/file/{fid}.html"));
    } else if site == "aventertainments.com" && rx!(r"\.m3u9$").is_match(url.path()) {
        let corrected = rx!(r"\.m3u9$")
            .replace_all(url.path(), ".m3u8")
            .into_owned();
        url.set_path(&corrected);
    }
    if site != "vvvvid.it" {
        url.set_fragment(None);
    }
    let key = match site {
        "wunschgutschein.de" | "wunschgutschein.at" => format!(
            "{site}://{fid}/index/{}",
            url.path().rsplit('/').next().ok_or(Error::InvalidUrl)?
        ),
        "groovesharing.com" | "2bay.org" | "byt.su" | "fil.su" | "livestream.com"
        | "pornone.com" => format!("{site}://{fid}"),
        _ if SCRIPT.contains(&site) => format!("{site}://{fid}"),
        _ => url.to_string(),
    };
    url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    validate(site, &url)?;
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
