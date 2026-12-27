use super::{Error, Url, first, on_domain, rx, validate};

pub const ALL_DOMAINS: &[&str] = &[
    "microsoft.com",
    "windowsupdate.com",
    "lololyrics.com",
    "postimages.org",
    "postimg.cc",
    "postlmg.cc",
    "soundclick.com",
    "sfile.mobi",
    "72dj.com",
    "videobox.com",
    "videoboxdecrypted.com",
    "rufox.ru",
    "primemusic.ru",
    "prime-music.net",
    "primemusic.cc",
    "primemusic.me",
    "freshmusic.club",
    "newhit.me",
    "new-hits.ru",
    "alphatv.gr",
    "snipboard.io",
    "snag.gy",
    "nfomation.net",
    "mixupload.org",
    "mixupload.com",
    "megafiles.io",
    "megafile.cc",
    "hostr.co",
    "localhostr.com",
    "nippyshare.com",
    "nippyspace.com",
    "nippyfile.com",
    "yolobit.com",
];

fn primary(d: &'static str) -> &'static str {
    match d {
        "windowsupdate.com" => "microsoft.com",
        "postimg.cc" | "postlmg.cc" => "postimages.org",
        "videoboxdecrypted.com" => "videobox.com",
        "prime-music.net" | "primemusic.cc" | "primemusic.me" | "freshmusic.club" | "newhit.me"
        | "new-hits.ru" => "primemusic.ru",
        "snag.gy" => "snipboard.io",
        "mixupload.com" => "mixupload.org",
        "megafile.cc" => "megafiles.io",
        "localhostr.com" => "hostr.co",
        _ => d,
    }
}
pub(super) fn allowed(site: &str, h: &str) -> bool {
    ALL_DOMAINS
        .iter()
        .any(|d| primary(d) == site && on_domain(h, d))
        || matches!((site, h), ("72dj.com", "mp372dj.lianzhixiu.com"))
        || site == "soundclick.com" && on_domain(h, "soundclick.net")
}
fn host(h: &str) -> Option<&'static str> {
    let d = ALL_DOMAINS.iter().copied().find(|d| on_domain(h, d))?;
    let prefix = h.strip_suffix(d)?;
    let ok = match d {
        "microsoft.com" | "windowsupdate.com" => prefix == "download.",
        "rufox.ru" => matches!(prefix, "files." | "www.files." | "video."),
        "videobox.com" => false,
        "new-hits.ru" => rx!(r"^(?:www\.)?(?:[a-z0-9]+\.)?$").is_match(prefix),
        "snipboard.io" | "snag.gy" => matches!(prefix, "" | "www." | "i."),
        _ => matches!(prefix, "" | "www."),
    };
    ok.then_some(primary(d))
}
pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub key: String,
    pub fid: String,
}
fn identify(site: &str, u: &Url) -> Option<String> {
    let p = u.path();
    let q = &u[url::Position::BeforePath..url::Position::AfterQuery];
    let lower = p.to_ascii_lowercase();
    let re = match site {
        "microsoft.com" => {
            if u.host_str()? == "download.microsoft.com" && !lower.starts_with("/download/") {
                return None;
            }
            return p
                .rsplit('/')
                .next()
                .and_then(crate::hostweb::text::url_name);
        }
        "lololyrics.com" => {
            return first(
                rx!(r"^/(?:free-|ftdownload\.php\?download&id=)([0-9]+)$"),
                q,
            )
            .map(str::to_owned);
        }
        "postimages.org" if !lower.starts_with("/gallery") => rx!(r"^/([a-z0-9]+)$"),
        "soundclick.com" => {
            let re = rx!(
                r"^/(?:bands/page_songInfo|html5/v4/player|music/songInfo)\.cfm\?(?:bandID=[0-9]+&)?songID=([0-9]+)$"
            );
            return first(re, q).map(str::to_owned);
        }
        "sfile.mobi" if !lower.starts_with("/loads") => rx!(r"^/([a-z0-9]+)$"),
        "72dj.com" => rx!(r"^/(?:down|play)/([0-9]+)\.htm$"),
        "videobox.com" if u.scheme() == "http" => rx!(r"^/decryptedscene/([0-9]+)$"),
        "rufox.ru" if u.host_str()? == "video.rufox.ru" => rx!(r"^/play/([0-9]+)$"),
        "rufox.ru" => {
            return first(rx!(r"^/\?(?:Act=byCategory&)?k=([a-z0-9]+)$"), q).map(str::to_owned);
        }
        "primemusic.ru" => rx!(r"^/Media-page-([0-9]+)\.html$"),
        "alphatv.gr" => {
            if !rx!(r"^/.+vtype=[a-z0-9]+&vid=[0-9]+.+$").is_match(q) {
                return None;
            }
            return first(rx!(r"&vid=([0-9]+)"), q).map(str::to_owned);
        }
        "snipboard.io" => rx!(r"^/([a-z0-9]+)\.jpg$"),
        "nfomation.net" => rx!(r"^/info/([0-9]+)\..+\.nfo$"),
        "mixupload.org" => rx!(r"^/(?:[a-z]{2}/)?track/[\w-]+-([0-9]+)$"),
        "megafiles.io" => rx!(r"^/d/([a-z0-9]+)/[a-z0-9-]+$"),
        "hostr.co" => rx!(r"^/([a-z0-9]+)$"),
        "nippyshare.com" | "nippyspace.com" | "nippyfile.com" | "yolobit.com" => {
            rx!(r"^/v/([a-z0-9]+)$")
        }
        _ => return None,
    };
    first(re, p).map(str::to_owned)
}
pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    let site = url.host_str().and_then(host).ok_or(Error::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(Error::InvalidUrl);
    }
    url.set_fragment(None);
    let fid = identify(site, &url).ok_or(Error::InvalidUrl)?;
    if site != "videobox.com" {
        url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
        validate(site, &url)?;
    }
    if !matches!(
        site,
        "microsoft.com" | "alphatv.gr" | "soundclick.com" | "rufox.ru"
    ) {
        url.set_query(None);
    }
    let replacement = match site {
        "lololyrics.com" => Some(format!("https://www.lololyrics.com/free-{fid}")),
        "soundclick.com" => Some(format!(
            "https://www.soundclick.com/music/songInfo.cfm?songID={fid}"
        )),
        "72dj.com" => Some(format!("https://www.72dj.com/down/{fid}.htm")),
        "hostr.co" => Some(format!("https://hostr.co/{fid}")),
        "snipboard.io" => Some(format!("https://i.snipboard.io/{fid}.jpg")),
        "rufox.ru" if url.path() == "/" => Some(format!(
            "https://{}/?Act=byCategory&k={fid}",
            url.host_str().ok_or(Error::InvalidUrl)?
        )),
        _ => None,
    };
    if let Some(s) = replacement {
        url = Url::parse(&s).map_err(|_| Error::InvalidUrl)?;
    }
    let key = match site {
        "microsoft.com" | "videobox.com" | "rufox.ru" | "primemusic.ru" => url.to_string(),
        _ => format!("{site}://{fid}"),
    };
    Ok(Link {
        site,
        url,
        key,
        fid,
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
