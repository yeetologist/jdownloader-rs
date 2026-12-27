use super::{Error, Url, first, on_domain, rx, validate};
pub const ALL_DOMAINS: &[&str] = &[
    "yimuhe.com",
    "studfiles.net",
    "studfile.net",
    "studfiles.ru",
    "doodrive.com",
    "up2sha.re",
    "naughtymachinima.com",
    "makinamania.net",
    "makinamania.com",
    "milfzr.com",
    "vidyard.com",
    "fanfox.net",
    "mangahome.com",
    "likee.video",
    "sextvx.com",
    "puls4.com",
    "boysfood.com",
    "al4a.com",
    "suno.com",
    "suno.ai",
    "coub.com",
];
fn primary(h: &str) -> Option<&'static str> {
    match h.strip_prefix("www.").unwrap_or(h) {
        "studfile.net" | "studfiles.ru" => Some("studfiles.net"),
        "makinamania.com" => Some("makinamania.net"),
        "mangahome.com" => Some("fanfox.net"),
        "suno.ai" => Some("suno.com"),
        _ if h == "l.likee.video" => Some("likee.video"),
        _ if rx!(r"^[a-z0-9]+\.vidyard\.com$").is_match(h) => Some("vidyard.com"),
        d => ALL_DOMAINS.iter().copied().find(|s| *s == d),
    }
}
pub(super) fn allowed(site: &str, h: &str) -> bool {
    let extra: &[&str] = match site {
        "studfiles.net" => &["studfile.net", "studfiles.ru"],
        "makinamania.net" => &["makinamania.com"],
        "fanfox.net" => &[
            "mangahome.com",
            "mangahere.cc",
            "mangafox.me",
            "mangafox.la",
            "mangafox.com",
            "mfcdn.net",
            "mangacdn.net",
        ],
        "suno.com" => &["suno.ai"],
        "likee.video" => &[
            "like-video.com",
            "likeevideo.com",
            "likee.com",
            "like.video",
        ],
        "puls4.com" => &["p7s1video.net", "prosiebensat1.tv"],
        "coub.com" => &[
            "coubsecure-s.akamaihd.net",
            "coub-attachments.akamaized.net",
        ],
        _ => &[],
    };
    on_domain(h, site) || extra.iter().any(|s| on_domain(h, s))
}
pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub key: String,
    pub fid: String,
}
fn identify(site: &str, u: &Url) -> Option<String> {
    let q = &u[url::Position::BeforePath..url::Position::AfterQuery];
    let re = match site {
        "yimuhe.com" => rx!(r"^/(?:file|down)-([0-9]+)\.html$"),
        "studfiles.net" => rx!(r"^/preview/([0-9]+)/?$"),
        "doodrive.com" => rx!(r"^/f/([a-z0-9]+)$"),
        "up2sha.re" => rx!(r"^/file\?f=([a-z0-9]+)(?:&token=[a-z0-9]+)?$"),
        "naughtymachinima.com" => rx!(r"^/video/([0-9]+)(?:/[a-z0-9_-]+)?$"),
        "makinamania.net" => rx!(
            r"^/((?:download/|descargar-).+|index\.php\?action=dlattach;topic=[0-9]+(?:\.0)?;attach=[0-9]+)$"
        ),
        "milfzr.com" if u.path() == "/" => rx!(r"^/\?p=([0-9]+)$"),
        "milfzr.com" => rx!(r"^/([a-z0-9%-]+)/?$"),
        "vidyard.com" => rx!(r"^/watch/([a-z0-9_-]+)$"),
        "fanfox.net" => rx!(r"^/manga/([^/?]+/(?:v[a-z0-9]+/)?c[0-9.]+/[0-9]+\.html)$"),
        "likee.video" if u.host_str() == Some("l.likee.video") => rx!(r"^/v/([a-z0-9]+)$"),
        "likee.video" if u.path() == "/trending" => rx!(r"^/trending\?postId=([0-9]+).*$"),
        "likee.video" => rx!(r"^/@[^/?]+/video/([0-9]+)$"),
        "sextvx.com" | "al4a.com" if q.starts_with("/embed/") => rx!(r"^/embed/([0-9]+)$"),
        "boysfood.com" if q.starts_with("/embed/") => rx!(r"^/embed/([0-9]+)/?$"),
        "sextvx.com" => rx!(r"^/(?:[a-z]{2}/)?video/([0-9]+)/[a-z0-9-]+$"),
        "boysfood.com" => rx!(r"^/(?:free-porn-videos|videos)/([0-9]+)/[a-z0-9-]+$"),
        "al4a.com" => rx!(r"^/video/[a-z0-9-]+-([0-9]+)\.html$"),
        "puls4.com" => rx!(r"^/(.+)$"),
        "suno.com" => rx!(r"^/song/([a-f0-9-]{32,36})$"),
        "coub.com" => rx!(r"^/(?:view|embed)/([a-z0-9]+)$"),
        _ => return None,
    };
    first(re, q).map(str::to_owned)
}
pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https") || url.port().is_some() {
        return Err(Error::InvalidUrl);
    }
    url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    url.set_fragment(None);
    let site = primary(url.host_str().ok_or(Error::InvalidUrl)?).ok_or(Error::InvalidUrl)?;
    validate(site, &url)?;
    let fid = identify(site, &url).ok_or(Error::InvalidUrl)?;
    if site == "yimuhe.com" {
        url.set_host(Some("www.yimuhe.com"))
            .map_err(|_| Error::InvalidUrl)?;
        url.set_path(&format!("/file-{fid}.html"));
    }
    let key = match site {
        "makinamania.net" | "puls4.com" => raw.to_owned(),
        "milfzr.com" if url.query().is_none() => raw.to_owned(),
        "likee.video" if url.host_str() == Some("l.likee.video") => raw.to_owned(),
        "fanfox.net" => fid.clone(),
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
