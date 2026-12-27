use super::{Error, Url, first, on_domain, rx};
pub const ALL_DOMAINS: &[&str] = &[
    "freetp.org",
    "bestcam.tv",
    "nubilefilms.com",
    "vdisk.weibo.com",
    "free18.net",
    "picstate.com",
    "unkn0wn.cloud",
    "manhub.com",
    "vidble.com",
    "cloudup.com",
    "pornez.net",
    "boobinspector.com",
    "transfiles.ru",
    "dctp.tv",
    "xueqiupan.com",
    "collectionofbestporn.com",
];

pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub fid: String,
    pub key: String,
}
pub(super) fn allowed(site: &str, h: &str) -> bool {
    on_domain(h, site) || site == "cloudup.com" && on_domain(h, "cldup.com")
}
pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    let host = url.host_str().ok_or(Error::InvalidUrl)?;
    let site = ALL_DOMAINS
        .iter()
        .copied()
        .find(|d| *d == host.strip_prefix("www.").unwrap_or(host))
        .ok_or(Error::InvalidUrl)?;
    super::validate(site, &url)?;
    if url.query().is_some() {
        return Err(Error::InvalidUrl);
    }
    url.set_fragment(None);
    let pattern = match site {
        "freetp.org" => rx!(r"^/getfile-([0-9]+)$"),
        "bestcam.tv" => rx!(r"^/(?:embed/)?([0-9]+)$"),
        "nubilefilms.com" => rx!(r"^/tube/watch/([0-9]+)$"),
        "vdisk.weibo.com" if url.scheme() == "http" => rx!(r"^/s/([a-z0-9]+)$"),
        "free18.net" => rx!(r"(?-i)^/video-([a-z0-9_-]+)-watch-[0-9]+\.html$"),
        "picstate.com" => rx!(r"^/view/full/([a-z0-9_-]+)$"),
        "unkn0wn.cloud" => rx!(r"(?-i)^/([a-z0-9]+)$"),
        "manhub.com" => rx!(r"^/watch/([0-9]+)/$"),
        "vidble.com" => rx!(r"^/(?:show|explore)/([a-z0-9]+)$"),
        "cloudup.com" if url.scheme() == "https" => rx!(r"(?-i)^/(i[a-zA-Z0-9_-]{10})$"),
        "pornez.net" => rx!(r"^/video([a-z0-9_]+)(?:/[a-z0-9_-]+/?)?$"),
        "boobinspector.com" => rx!(r"^/videos/(?:embed/)?([0-9]+)$"),
        "transfiles.ru" => rx!(r"^/([a-z0-9]+)$"),
        "dctp.tv" => rx!(r"(?-i)^/filme/([a-z0-9_-]+)/?$"),
        "xueqiupan.com" => rx!(r"^/file-([0-9]+)\.html$"),
        "collectionofbestporn.com" => rx!(r"(?-i)^/video/([a-z0-9-]+)\.html$"),
        _ => return Err(Error::InvalidUrl),
    };
    let fid = first(pattern, url.path())
        .ok_or(Error::InvalidUrl)?
        .to_owned();
    match site {
        "bestcam.tv" => url.set_path(&format!("/{fid}")),
        "vidble.com" => {
            url = Url::parse(&format!("https://www.vidble.com/show/{fid}"))
                .map_err(|_| Error::InvalidUrl)?;
        }
        _ => {}
    }
    let key = match site {
        "freetp.org" | "vidble.com" => fid.clone(),
        "free18.net" | "picstate.com" | "dctp.tv" => url.to_string(),
        "nubilefilms.com" => format!("nubilefilms://{fid}"),
        _ => format!("{site}://{fid}"),
    };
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
