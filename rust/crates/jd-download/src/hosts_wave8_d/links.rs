use super::{Error, Url, first, on_domain, rx, validate};
pub const ALL_DOMAINS: &[&str] = &[
    "gfile.ro",
    "videopress.com",
    "youramateurporn.com",
    "rtl.de",
    "vox.de",
    "frauenzimmer.de",
    "vip.de",
    "wetter.de",
    "sport.de",
    "kochbar.de",
    "filesonic.me",
    "anonym.ninja",
    "vivud.com",
    "pandora.tv",
    "video.google.com",
    "video.google.de",
    "googlevideo.com",
    "googleusercontent.com",
    "drive.google.com",
    "vipissy.com",
    "jizzbunker.com",
    "luxuretv.com",
    "homemoviestube.com",
    "rghost.net",
    "rghost.ru",
    "rgho.st",
    "boyztube.com",
    "boxca.com",
    "ironfiles.net",
];

pub(super) fn rtl(site: &str) -> bool {
    matches!(
        site,
        "rtl.de"
            | "vox.de"
            | "frauenzimmer.de"
            | "vip.de"
            | "wetter.de"
            | "sport.de"
            | "kochbar.de"
    )
}
pub(super) fn allowed(site: &str, h: &str) -> bool {
    let extra: &[&str] = match site {
        "videopress.com" => &[
            "public-api.wordpress.com",
            "videos.files.wordpress.com",
            "videos.wordpress.com",
            "videopress.files.wordpress.com",
        ],
        "video.google.com" => &[
            "video.google.de",
            "googlevideo.com",
            "googleusercontent.com",
            "drive.google.com",
        ],
        "rghost.net" => &["rghost.ru", "rgho.st"],
        s if rtl(s) => &["rtl.de", "rtl.de.edgesuite.net"],
        _ => &[],
    };
    on_domain(h, site) || extra.iter().any(|d| on_domain(h, d))
}

pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub key: String,
    pub fid: String,
}
fn primary(h: &str) -> Option<&'static str> {
    if rx!(r"^(?:[a-z0-9]+\.)?(?:rghost\.(?:ru|net)|rgho\.st)$").is_match(h) {
        return Some("rghost.net");
    }
    if rx!(r"^[a-z0-9]+\.rtl\.de$").is_match(h) {
        return Some("rtl.de");
    }
    if on_domain(h, "channel.pandora.tv") {
        return Some("pandora.tv");
    }
    if h == "en.luxuretv.com" {
        return Some("luxuretv.com");
    }
    let google = rx!(
        r"^(?:[\w-]+\.googlevideo\.com|\w+\.googleusercontent\.com|[\w.-]+\.drive\.google\.com)$"
    );
    if h != "translate.googleusercontent.com" && google.is_match(h) {
        return Some("video.google.com");
    }
    match h.strip_prefix("www.").unwrap_or(h) {
        "members.vipissy.com" => Some("vipissy.com"),
        "video.google.de" => Some("video.google.com"),
        "vipissy.com"
        | "googlevideo.com"
        | "googleusercontent.com"
        | "drive.google.com"
        | "rghost.net"
        | "rghost.ru"
        | "rgho.st" => None,
        d => ALL_DOMAINS.iter().copied().find(|s| *s == d),
    }
}
fn identify(site: &str, u: &Url) -> Option<String> {
    let q = &u[url::Position::BeforePath..];
    let h = u.host_str()?;
    let re = match site {
        "gfile.ro" => rx!(r"^/\?do=fD&fI=([a-f0-9]{32})$"),
        "videopress.com" => rx!(r"^/(?:embed|v)/([a-z0-9]+)$"),
        "youramateurporn.com" if q.starts_with("/embed/") => rx!(r"^/embed/([0-9]+)$"),
        "youramateurporn.com" => rx!(r"^/video/[\w-]+-([0-9]+)\.html$"),
        "sport.de" => rx!(r"^/(.+)$"),
        s if rtl(s) => rx!(r"^/([a-z0-9/-]+)\.html$"),
        "filesonic.me" => rx!(r"^/download\.php\?id=([a-f0-9]{21})$"),
        "anonym.ninja" => rx!(r"^/download/([a-z0-9]+)$"),
        "vivud.com" => rx!(r"^/video/([0-9]+)/$"),
        "pandora.tv" if on_domain(h, "channel.pandora.tv") => rx!(r"^/channel/video\.ptv\?(.+)$"),
        "pandora.tv" => rx!(r"^/my\.[^/?]+/([0-9]+)$"),
        "video.google.com" if on_domain(h, "googleusercontent.com") => rx!(r"^/(.+)$"),
        "video.google.com"
            if on_domain(h, "googlevideo.com") || on_domain(h, "drive.google.com") =>
        {
            rx!(r"^/(videoplayback\?.+)$")
        }
        "video.google.com" => rx!(
            r"^/(?:videoplay\?docid=|googleplayer\.swf\?autoplay=1&fs=true&fs=true&docId=)(-?[0-9]+)$"
        ),
        "vipissy.com" => rx!(r"^/updates/video-([^/]+)/$"),
        "jizzbunker.com" => rx!(r"^/(?:[a-z]{2}/)?([0-9]+)/[a-z0-9-]+\.html$"),
        "luxuretv.com" => rx!(r"^/videos/[a-z0-9-]+-([0-9]+)\.html$"),
        "homemoviestube.com" => rx!(r"^/videos/([0-9]+)/[a-z0-9-]+\.html$"),
        "rghost.net" => rx!(r"^(/.+)$"),
        "boyztube.com" => rx!(r"^/[a-z0-9-]+/watch/([a-z0-9_-]+)\.html$"),
        "boxca.com" => rx!(r"^/([a-z0-9]{12})(?:/[^/?]+/?)?$"),
        "ironfiles.net" => rx!(r"^/file/download/id/([0-9]+(?:/key/[a-z0-9]+)?)$"),
        _ => return None,
    };
    first(re, q).map(str::to_owned)
}
fn correct(site: &str, u: &mut Url, fid: &mut String) -> Result<(), Error> {
    let path = u.path();
    match site {
        "pandora.tv" => {
            if let Some(user) = first(rx!(r"^/my\.([^/]+)/"), path) {
                let channel = "https://en.channel.pandora.tv/channel/video.ptv";
                *u = Url::parse(&format!("{channel}?ch_userid={user}&prgid={fid}&ref=cate"))
                    .map_err(|_| Error::InvalidUrl)?;
            }
            first(rx!(r"[?&]prgid=([0-9]+)"), u.as_str())
                .unwrap_or(u.as_str())
                .clone_into(fid);
        }
        "video.google.com"
            if matches!(
                u.host_str().unwrap_or_default().trim_start_matches("www."),
                "video.google.com" | "video.google.de"
            ) =>
        {
            *u = Url::parse(&format!("https://video.google.com/videoplay?docid={fid}"))
                .map_err(|_| Error::InvalidUrl)?;
        }
        "rghost.net" => {
            if u.scheme() == "http"
                && (rx!(r"^/private/[a-z0-9]+/[a-f0-9]{32}/.+").is_match(path)
                    || (!path.starts_with("/private/") && rx!(r"^/[a-z0-9]+/.+").is_match(path)))
            {
                let (prefix, _) = path.rsplit_once('/').ok_or(Error::InvalidUrl)?;
                let new_path = prefix.to_owned();
                u.set_path(&new_path);
                u.set_query(None);
            } else if let Some(prefix) = path.strip_suffix(".view") {
                let new_path = prefix.to_owned();
                u.set_path(&new_path);
            }
            u.set_host(Some("rghost.net"))
                .map_err(|_| Error::InvalidUrl)?;
            u[url::Position::BeforePath..].clone_into(fid);
        }
        _ => {}
    }
    Ok(())
}
pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || url.password().is_some()
        || !url.username().is_empty()
    {
        return Err(Error::InvalidUrl);
    }
    url.set_fragment(None);
    let site = primary(url.host_str().ok_or(Error::InvalidUrl)?).ok_or(Error::InvalidUrl)?;
    let mut fid = identify(site, &url).ok_or(Error::InvalidUrl)?;
    correct(site, &mut url, &mut fid)?;
    let key = match site {
        "pandora.tv" | "ironfiles.net" => fid.clone(),
        "video.google.com" if url.host_str() == Some("video.google.com") => {
            format!("http://video.google.com/videoplay?docid={fid}")
        }
        "video.google.com" | "vipissy.com" | "vivud.com" => url.to_string(),
        s if rtl(s) => url.to_string(),
        _ => format!("{site}://{fid}"),
    };
    url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    validate(site, &url)?;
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
