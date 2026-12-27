use super::{Error, Url, first, on_domain, rx, validate};
pub const ALL_DOMAINS: &[&str] = &[
    "docworkspace.com",
    "docs.wps.com",
    "secure-hold.net",
    "free-mp3-download.net",
    "sextube-6.com",
    "gaskrank.tv",
    "odrive.com",
    "wushare.com",
    "2shared.com",
    "subscene.com",
    "douyin.com",
    "iesdouyin.com",
    "rarwp.com",
    "rarclouds.com",
    "xingyaodisk.com",
    "xingyaopan.com",
    "expfile.com",
    "500px.com",
    "docplayer.net",
    "pscp.tv",
];
fn primary(h: &str) -> Option<&'static str> {
    if rx!(r"^[a-z]{2}\.(?:docworkspace|docs\.wps)\.com$").is_match(h) {
        return Some("docworkspace.com");
    }
    if rx!(r"^\w+\.subscene\.com$").is_match(h) {
        return Some("subscene.com");
    }
    match h.strip_prefix("www.").unwrap_or(h) {
        "docs.wps.com" | "docworkspace.com" => None,
        "iesdouyin.com" => Some("douyin.com"),
        "rarclouds.com" => Some("rarwp.com"),
        "xingyaopan.com" => Some("xingyaodisk.com"),
        d => ALL_DOMAINS.iter().copied().find(|s| *s == d),
    }
}
pub(super) fn allowed(site: &str, h: &str) -> bool {
    let extra: &[&str] = match site {
        "docworkspace.com" => &["wps.com", "wpscdn.com"],
        "free-mp3-download.net" => &["api.deezer.com"],
        "douyin.com" => &[
            "iesdouyin.com",
            "douyinvod.com",
            "douyinpic.com",
            "aweme.snssdk.com",
            "amemv.com",
            "bytecdn.cn",
        ],
        "rarwp.com" => &["rarclouds.com"],
        "xingyaodisk.com" => &["xingyaopan.com"],
        "500px.com" => &["500px.org", "500px.net"],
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
fn identify(site: &str, u: &Url) -> Option<String> {
    let q = &u[url::Position::BeforePath..url::Position::AfterQuery];
    let re = match site {
        "docworkspace.com" => rx!(r"^/[dl]/([a-z0-9]+)$"),
        "secure-hold.net" => rx!(r"^/wget/\?key=([a-z0-9]+)$"),
        "free-mp3-download.net" => rx!(r"^/download\.php\?id=([0-9]+)(?:&q=[a-z0-9_/+=%-]+)?$"),
        "sextube-6.com" if q.starts_with("/video/") => rx!(r"^/video/([a-z0-9-]+)\.html$"),
        "sextube-6.com" => rx!(r"^/flplayer\.php\?id=([0-9]+)$"),
        "gaskrank.tv" => rx!(r"^/tv/[a-z0-9_-]+/([a-z0-9_-]+)\.htm$"),
        "odrive.com" => rx!(r"^/(?:s|folder)/([^?]+)$"),
        "wushare.com" => rx!(r"^/file/([a-z0-9]+)$"),
        "2shared.com" => rx!(r"^/(?:audio|file|video|photo|document)/([^/?]+)/[\w.-]+$"),
        "subscene.com" if q.starts_with("/subtitles/") => {
            rx!(r"^/subtitles/[a-z0-9_-]+/[a-z0-9_-]+/([0-9]+)$")
        }
        "subscene.com" => rx!(r"^/[a-z0-9]+/[a-z0-9-]+/subtitle-([0-9]+)\.aspx$"),
        "douyin.com" => rx!(r"^/(?:share/)?video/([0-9]+)/?$"),
        "rarwp.com" => rx!(r"^/(?:fs|down2?)/([a-z0-9]+)$"),
        "xingyaodisk.com" => rx!(r"^/(?:fs|down)/([a-z0-9]+)$"),
        "expfile.com" => rx!(r"^/(?:file|down2?)-([0-9]+)\.html$"),
        "500px.com" => rx!(r"^/photo/([0-9]+)(?:/[^/?]+)?$"),
        "docplayer.net" => rx!(r"^/([0-9]+)-[a-z0-9-]+\.html$"),
        "pscp.tv" => rx!(r"^/w/(.+)$"),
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
    if url.host_str() == Some("odrivedecrypted") {
        if !url.username().is_empty() || url.password().is_some() {
            return Err(Error::InvalidUrl);
        }
        if !url.path().starts_with("/s/") && !url.path().starts_with("/folder/") {
            let fid = first(rx!(r"^/(.+)$"), url.path())
                .ok_or(Error::InvalidUrl)?
                .to_owned();
            return Ok(Link {
                site: "odrive.com",
                url,
                key: raw.to_owned(),
                fid,
            });
        }
        url.set_host(Some("odrive.com"))
            .map_err(|_| Error::InvalidUrl)?;
    }
    let site = primary(url.host_str().ok_or(Error::InvalidUrl)?).ok_or(Error::InvalidUrl)?;
    validate(site, &url)?;
    let fid = identify(site, &url).ok_or(Error::InvalidUrl)?;
    if site == "2shared.com" {
        let path = url.path().splitn(3, '/').nth(2).ok_or(Error::InvalidUrl)?;
        url.set_path(&format!("/file/{path}"));
    }
    let key = match site {
        "2shared.com" => rx!(r"/(?:audio|video|photo|document)/")
            .replace_all(raw, "/file/")
            .into_owned(),
        "sextube-6.com" if url.query().is_none() => raw.to_owned(),
        "odrive.com" if url.path().starts_with("/s/") => fid.clone(),
        "subscene.com" | "odrive.com" => raw.to_owned(),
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
