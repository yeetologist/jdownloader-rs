use super::{Error, Url, first, on_domain, rx};
macro_rules! domains {
    ($($primary:literal $(| $alias:literal)*),+) => {
        pub const ALL_DOMAINS:&[&str]=&[$($primary,$($alias,)*)+];
        fn domains_for(site:&str)->fn(&str)->bool {
            match site {
                $($primary => |h| on_domain(h,$primary) $(|| on_domain(h,$alias))*,)+
                _=> |_|false,
            }
        }
        fn primary(domain:&str)->Option<&'static str>{
            match domain {
                $($primary $(| $alias)* => Some($primary),)+
                _=>None,
            }
        }
    };
}
domains!(
    "video.mediaset.it",
    "hidrive.com" | "hidrive.strato.com",
    "fileshare.ro",
    "fileim.com",
    "filehost.ro",
    "solidfiles.com",
    "download.gg",
    "dlive.tv",
    "commons.wikimedia.org" | "wikipedia.org",
    "docdroid.net" | "docdro.id",
    "zaycev.net",
    "iycdn.com",
    "wistia.com" | "wistia.net",
    "facecast.net",
    "hyperfileshare.com",
    "anime-ultime.net"
);
pub(super) fn pages(site: &str) -> fn(&str) -> bool {
    match site {
        "video.mediaset.it" => |h| {
            on_domain(h, "mediaset.it")
                || on_domain(h, "mediaset.net")
                || h == "cdnselector.xuniplay.fdnames.com"
        },
        "solidfiles.com" => {
            |h| on_domain(h, "solidfiles.com") || on_domain(h, "solidfilesusercontent.com")
        }
        "commons.wikimedia.org" => {
            |h| on_domain(h, "wikimedia.org") || on_domain(h, "wikipedia.org")
        }
        "wistia.com" => |h| domains_for("wistia.com")(h) || h == "embedwistia-a.akamaihd.net",
        _ => domains_for(site),
    }
}
pub(super) struct Link {
    pub site: &'static str,
    pub fid: String,
    pub url: Url,
}
impl Link {
    pub fn id(&self) -> String {
        match self.site {
            "video.mediaset.it" | "commons.wikimedia.org" => self.url.to_string(),
            "docdroid.net" => self.fid.clone(),
            "hyperfileshare.com" => format!("hyperfilesharecom://{}", self.fid),
            "anime-ultime.net" => format!("alimeultimenet://file/{}", self.fid),
            _ => format!("{}://{}", self.site, self.fid),
        }
    }
}
fn path_id(site: &str, host: &str, path: &str) -> Option<String> {
    let bare = host.strip_prefix("www.").unwrap_or(host);
    let re = match site {
        "hidrive.com" if host == "my.hidrive.com" && path.starts_with("/share/") => {
            let c = rx!(r"^/share/([^/?#]+)#file_id=(.+)$").captures(path)?;
            return Some(format!("{}{}", c.get(1)?.as_str(), c.get(2)?.as_str()));
        }
        "hidrive.com" if host == "my.hidrive.com" => rx!(r"^/lnk/([a-z0-9]+)$"),
        "hidrive.com" if bare == "hidrive.strato.com" => rx!(r"^/wget([a-z0-9]+)$"),
        "commons.wikimedia.org" if rx!(r"^commons\.(?:\w+\.)?wikimedia\.org$").is_match(host) => {
            rx!(r"^/wiki/(File:[^&]+)$")
        }
        "commons.wikimedia.org" if rx!(r"^[a-z]{2}\.wikipedia\.org$").is_match(host) => {
            rx!(r"^/wiki/(?:[^/]+/media/)?([a-z0-9%].*)$")
        }
        "wistia.com" if bare == "ksmedia-gmbh.wistia.com" => rx!(r"^/medias/([a-z0-9]+)$"),
        "wistia.com" if host == "fast.wistia.net" => rx!(r"^/embed/iframe/([a-z0-9]+)$"),
        "wistia.com" if host == "fast.wistia.com" => {
            rx!(r"^/embed/medias/([a-z0-9]+)(?:\.jsonp?)?$")
        }
        "hidrive.com" | "wistia.com" | "commons.wikimedia.org" => return None,
        "hyperfileshare.com" if rx!(r"^[\w.]+$").is_match(host) => {
            rx!(r"^/(?:d/|download\.php\?code=)([a-f0-9]+)$")
        }
        _ if primary(bare) != Some(site) => return None,
        "video.mediaset.it" if rx!(r"^/video/.*\.html$").is_match(path) => {
            return Some(
                first(rx!(r"^/video/[^/]*/[^/]*/([0-9]+)/"), path)
                    .or_else(|| first(rx!(r"([0-9]+)\.html$"), path))
                    .unwrap_or_default()
                    .into(),
            );
        }
        "video.mediaset.it" => rx!(r"^/player/playerIFrame\.shtml\?id=([0-9]+)$"),
        "fileshare.ro" => rx!(r"^/(e[0-9]+)$"),
        "fileim.com" => rx!(r"^/file/([a-z0-9]+)\.html$"),
        "filehost.ro" => rx!(r"^/([0-9]+)$"),
        "solidfiles.com" => rx!(r"^/[dve]/([a-z0-9]+)$"),
        "download.gg" => rx!(r"^/(?:analyz|file|iframe)-([0-9]+_[a-f0-9]{16})$"),
        "dlive.tv" => rx!(r"^/p/(?:dlive-)?([^+/?]+\+[a-z0-9_-]+)$"),
        "docdroid.net" => rx!(r"^/([a-z0-9-]+)(?:/[^/]+)?$"),
        "zaycev.net" => rx!(r"^/pages/[0-9]+/([0-9]+)\.shtml$"),
        "iycdn.com" => rx!(r"^/(?:file|down)-([0-9]+)\.html$"),
        "facecast.net" => rx!(r"^/[vw]/([a-z0-9]+)$"),
        "anime-ultime.net" if path.starts_with("/ddl/") => rx!(r"^/ddl/([0-9]+)/orig/[^/#]+$"),
        "anime-ultime.net" => rx!(r"^/info-0-1/([0-9]+)(?:/[^/#]+)?$"),
        _ => return None,
    };
    first(re, path).map(str::to_owned)
}
fn parse(raw: &str) -> Option<Link> {
    let mut url = Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let host = url.host_str()?;
    let site = if rx!(r"^commons\.\w+\.wikimedia\.org$").is_match(host) {
        "commons.wikimedia.org"
    } else {
        primary(ALL_DOMAINS.iter().find(|d| on_domain(host, d))?)?
    };
    if (site == "fileshare.ro" && url.scheme() != "http")
        || (url.scheme() == "http"
            && (host == "fast.wistia.com"
                || site == "hidrive.com" && url.path().starts_with("/share/")))
    {
        return None;
    }
    let fid = path_id(site, host, &url[url::Position::BeforePath..])?;
    if site != "fileshare.ro" {
        url.set_scheme("https").ok()?;
    }
    let replacement = match site {
        "solidfiles.com" if url.path().starts_with("/e/") => {
            Some(format!("https://www.solidfiles.com/v/{fid}"))
        }
        "download.gg" => Some(format!("https://download.gg/file-{fid}")),
        "iycdn.com" => Some(format!("https://www.iycdn.com/file-{fid}.html")),
        "anime-ultime.net" => Some(format!("https://www.anime-ultime.net/info-0-1/{fid}")),
        _ => None,
    };
    if let Some(s) = replacement {
        url = Url::parse(&s).ok()?;
    }
    Some(Link { site, fid, url })
}
#[must_use]
pub fn is_file(url: &str) -> bool {
    parse(url).is_some()
}
pub fn canonical(url: &str) -> Result<String, Error> {
    Ok(parse(url).ok_or(Error::InvalidUrl)?.url.into())
}
pub fn link_id(url: &str) -> Result<String, Error> {
    Ok(parse(url).ok_or(Error::InvalidUrl)?.id())
}
#[must_use]
pub fn site_host(url: &str) -> Option<&'static str> {
    Some(parse(url)?.site)
}
pub(super) fn link(url: &Url) -> Result<Link, Error> {
    parse(url.as_str()).ok_or(Error::InvalidUrl)
}
