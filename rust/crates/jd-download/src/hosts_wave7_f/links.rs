use super::{Error, Url, first, on_domain, rx, validate};
pub const ALL_DOMAINS: &[&str] = &[
    "snotr.com",
    "mojevideo.sk",
    "file.karelia.ru",
    "file.kareliadecrypted.ru",
    "gaytube.com",
    "googlegroups.com",
    "vporno.tv",
    "amunet.cloud",
    "126disk.com",
    "126xy.com",
    "126xiazai.com",
    "trailers.apple.com",
    "appledecrypted.com",
    "123video.nl",
    "tenfiles.com",
    "tenfiles.info",
    "vitaminogretmen.com",
    "directimages.photobucket.com",
    "sharegadget.com",
    "leteckaposta.cz",
    "mysharegadget.com",
    "global-files.net",
    "xkcd.com",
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
            "file.karelia.ru" => {
                on_domain(h, "karelia.ru") || on_domain(h, "file.kareliadecrypted.ru")
            }
            "googlegroups.com" => h == "groups.google.com" || on_domain(h, "googleusercontent.com"),
            "vporno.tv" => on_domain(h, "vmedia.tv"),
            "126disk.com" => on_domain(h, "126xy.com") || on_domain(h, "126xiazai.com"),
            "trailers.apple.com" => on_domain(h, "apple.com"),
            "directimages.photobucket.com" => on_domain(h, "photobucket.com"),
            "sharegadget.com" => {
                on_domain(h, "leteckaposta.cz") || on_domain(h, "mysharegadget.com")
            }
            _ => false,
        }
}
fn domain(h: &str) -> Option<&'static str> {
    let bare = h.strip_prefix("www.").unwrap_or(h);
    Some(match bare {
        "file.kareliadecrypted.ru" => "file.karelia.ru",
        "126xy.com" | "126xiazai.com" => "126disk.com",
        "tenfiles.info" => "tenfiles.com",
        "leteckaposta.cz" | "mysharegadget.com" => "sharegadget.com",
        "directimages.photobucket.com" => return None,
        "appledecrypted.com" if h == bare => return None,
        _ if rx!(r"^(?:i[0-9]+|hosting)\.photobucket\.com$").is_match(h) => {
            "directimages.photobucket.com"
        }
        _ if rx!(r"^\w+\.appledecrypted\.com$").is_match(h)
            || rx!(r"^\w+\.apple\.com$").is_match(h) =>
        {
            "trailers.apple.com"
        }
        _ if on_domain(h, "mojevideo.sk") => "mojevideo.sk",
        _ if h.ends_with(".googlegroups.com") => "googlegroups.com",
        "googlegroups.com" => return None,
        _ => ALL_DOMAINS.iter().copied().find(|s| *s == bare)?,
    })
}
fn identity<'a>(site: &str, p: &'a str) -> Option<&'a str> {
    let re = match site {
        "snotr.com" => rx!(r"^/video/([0-9]+)$"),
        "mojevideo.sk" => rx!(r"^/video/([a-z0-9]+)/[_a-z]+\.html$"),
        "file.karelia.ru" => rx!(r"^/([a-z0-9]+)/[0-9]+$"),
        "gaytube.com" => rx!(r"^/media/([0-9]+)(?:/[a-z0-9-]+)?$"),
        "googlegroups.com" => rx!(r"^/web/(.+)$"),
        "vporno.tv" => rx!(r"^/([0-9]+)/.+$"),
        "amunet.cloud" => rx!(r"^/uploads/([^/]+)$"),
        "126disk.com" => rx!(r"^/(?:file|rf)view_([0-9]+)\.html$"),
        "trailers.apple.com" => rx!(r"^/(?:.*/)?([^/]+)$"),
        "123video.nl" => rx!(r"^/sexvideo/([0-9]+)$"),
        "tenfiles.com" => rx!(r"^/file/([a-z0-9]+)$"),
        "vitaminogretmen.com" => rx!(r"^/(?:videolar/video-detay|video)/([0-9]+)$"),
        "directimages.photobucket.com" => rx!(r"^/albums/\w+/\w+/([^/]+\.(?:jpg|png|gif|webp))$"),
        "sharegadget.com" => rx!(r"^/([0-9]+)$"),
        "global-files.net" => rx!(r"^/([a-z0-9]+)$"),
        "xkcd.com" => rx!(r"^/([0-9]+)/$"),
        _ => return None,
    };
    first(re, p)
}
pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https") || url.port().is_some() {
        return Err(Error::InvalidUrl);
    }
    let host = url.host_str().ok_or(Error::InvalidUrl)?;
    let site = domain(host).ok_or(Error::InvalidUrl)?;
    let fid = identity(site, url.path())
        .ok_or(Error::InvalidUrl)?
        .to_owned();
    if site == "trailers.apple.com" {
        if !host.ends_with(".appledecrypted.com")
            && host != "trailers.apple.com"
            && !rx!(r"\.(mov|mp4|m4v)$").is_match(url.path())
        {
            return Err(Error::InvalidUrl);
        }
        let corrected = host.replace(".appledecrypted.com", ".apple.com");
        url.set_host(Some(&corrected))
            .map_err(|_| Error::InvalidUrl)?;
    } else if site == "tenfiles.com" {
        let corrected = host.replace("tenfiles.info", "tenfiles.com");
        url.set_host(Some(&corrected))
            .map_err(|_| Error::InvalidUrl)?;
    } else if site == "126disk.com" {
        url.set_path(&format!("/fileview_{fid}.html"));
    }
    let key = match site {
        "126disk.com" | "global-files.net" => fid.clone(),
        "amunet.cloud"
        | "123video.nl"
        | "tenfiles.com"
        | "vitaminogretmen.com"
        | "sharegadget.com"
        | "xkcd.com" => format!("{site}://{fid}"),
        _ => url.to_string(),
    };
    url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    url.set_fragment(None);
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
