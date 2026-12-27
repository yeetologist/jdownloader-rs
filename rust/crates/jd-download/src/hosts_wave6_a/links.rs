use super::{Error, Url, first, on_domain, rx, validate};

pub const ALL_DOMAINS: &[&str] = &[
    "flash-files.com",
    "gigapeta.com",
    "tvigle.ru",
    "porrfilmer.biz",
    "pornhex.com",
    "pornos.cc",
    "sexmovieporn.com",
    "porno-austria.at",
    "omapornos.com",
    "firefile.cc",
    "nonktube.com",
    "luscious.net",
    "kshared.com",
    "sdilej.cz",
    "issuu.com",
    "gigabaza.ru",
    "xunniuyun.com",
    "xunniufxpan.com",
    "xunniuwp.com",
    "xunniufxp.com",
    "xunniu-pan.com",
    "xunniufile.com",
    "xunniupan.co",
    "xunniupan.com",
    "xun-niu.com",
    "567yun.cn",
    "567file.com",
    "567pan.cn",
    "kwik.cx",
    "kwik.si",
];

fn primary(h: &str) -> Option<&'static str> {
    Some(match h {
        "sexmovieporn.com" => "pornos.cc",
        "xunniufxpan.com" | "xunniuwp.com" | "xunniufxp.com" | "xunniu-pan.com"
        | "xunniufile.com" | "xunniupan.co" | "xunniupan.com" | "xun-niu.com" => "xunniuyun.com",
        "567file.com" | "567pan.cn" => "567yun.cn",
        "kwik.si" => "kwik.cx",
        _ => ALL_DOMAINS.iter().copied().find(|d| *d == h)?,
    })
}

pub(super) fn allowed(site: &str, h: &str) -> bool {
    ALL_DOMAINS
        .iter()
        .any(|d| primary(d) == Some(site) && on_domain(h, d))
}
pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub fid: String,
    pub key: String,
}
fn domain(h: &str) -> Option<&'static str> {
    match h {
        "www.tvigle.ru" | "cloud.tvigle.ru" => Some("tvigle.ru"),
        "tvigle.ru" | "www.firefile.cc" | "www.issuu.com" => None,
        _ if rx!(r"^(?:[a-z0-9_]+\.)*gigapeta\.com$").is_match(h) => Some("gigapeta.com"),
        _ => primary(h.strip_prefix("www.").unwrap_or(h)),
    }
}
fn identity<'a>(site: &str, u: &'a Url) -> Option<&'a str> {
    let p = u.path();
    let re = match site {
        "flash-files.com" => rx!(r"^/([a-z0-9_-]+)$"),
        "gigapeta.com" => rx!(r"^/dl/([a-z0-9_]+)$"),
        "tvigle.ru" if u.host_str() == Some("cloud.tvigle.ru") => rx!(r"^/video/([0-9]+)$"),
        "tvigle.ru" => rx!(r"^/video/([a-z0-9-]+)/$"),
        "porrfilmer.biz" => rx!(r"^/video/([0-9]+)/[^/]+/?$"),
        "pornhex.com" if rx!(r"^/video/embed").is_match(p) => rx!(r"^/video/embed/([a-z0-9]+)$"),
        "pornhex.com" => rx!(r"^/video/([a-z0-9_-]+)$"),
        "pornos.cc" | "porno-austria.at" => rx!(r"^/([a-z0-9-]+/[a-z0-9-]+\.html)$"),
        "omapornos.com" => rx!(r"^/([0-9]+-[a-z0-9-]+\.html)/$"),
        "firefile.cc" => rx!(r"^/drive/s/([a-z0-9]+)![a-z0-9]+$"),
        "nonktube.com" => rx!(r"^/video/([a-z0-9-]+)$"),
        "luscious.net" if rx!(r"^/albums/").is_match(p) => return None,
        "luscious.net" => {
            return first(rx!(r"^/videos/([a-z0-9_-]+)$"), p)
                .or_else(|| first(rx!(r"^/.*/id/([0-9]+)/?$"), p));
        }
        "kshared.com" => rx!(r"^/file/([a-z0-9]+)(?:/[^/]+)?$"),
        "sdilej.cz" => rx!(r"^/([a-f0-9]+)(?:/[a-z0-9.-]+)?$"),
        "issuu.com" => rx!(r"^/[a-z0-9_.-]+/docs/([a-z0-9_-]+)$"),
        "gigabaza.ru" => rx!(r"^/download/([0-9]+)\.html$"),
        "xunniuyun.com" => rx!(r"^/(?:file|down2?)-([a-z0-9]+)\.html$"),
        "567yun.cn" => rx!(r"^/(?:file|down2?)-([0-9]+)\.html$"),
        "kwik.cx" => rx!(r"^/(?:f|e)/([a-z0-9]+)$"),
        _ => return None,
    };
    first(re, p)
}
pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    let site = domain(url.host_str().ok_or(Error::InvalidUrl)?).ok_or(Error::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https") || url.port().is_some() {
        return Err(Error::InvalidUrl);
    }
    let original = url.to_string();
    url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    validate(site, &url)?;
    let fid = identity(site, &url).ok_or(Error::InvalidUrl)?.to_owned();
    url.set_fragment(None);
    match site {
        "xunniuyun.com" => {
            url = Url::parse(&format!("https://www.{site}/file-{fid}.html"))
                .map_err(|_| Error::InvalidUrl)?;
        }
        "kwik.cx" => url.set_path(&format!("/f/{fid}")),
        _ => {}
    }
    let key = match site {
        "tvigle.ru" | "pornos.cc" | "porno-austria.at" | "omapornos.com" | "issuu.com" => original,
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
