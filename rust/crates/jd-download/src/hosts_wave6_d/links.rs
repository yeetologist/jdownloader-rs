use super::{Error, Url, first, on_domain, rx};

pub const ALL_DOMAINS: &[&str] = &[
    "parteeey.de",
    "researchgate.net",
    "degoo.com",
    "cloud.degoo.com",
    "simfileshare.net",
    "simfil.es",
    "bitporno.to",
    "bitporno.sx",
    "bitporno.com",
    "rosefile.net",
    "rsfile.cc",
    "datpiff.com",
    "biguz.net",
    "aporntv.com",
    "ak.sv",
    "akwam.to",
    "akwam.org",
    "akwam.cx",
    "akwam.cc",
    "akwam.bond",
    "akwam.cz",
    "akwam.news",
    "akwam.im",
    "zmags.com",
    "viewer.zmags.com",
    "uptoearn.xyz",
    "uploadfile.pl",
    "wyslij-plik.pl",
    "wrzucplik.pl",
    "web.de",
    "video.haberturk.com",
    "haberturk.com",
    "wsj.com",
    "barrons.com",
    "allthingsd.com",
];

pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub fid: String,
    pub key: String,
}

fn primary(domain: &'static str) -> &'static str {
    match domain {
        "cloud.degoo.com" => "degoo.com",
        "viewer.zmags.com" => "zmags.com",
        "simfil.es" => "simfileshare.net",
        "bitporno.com" | "bitporno.sx" => "bitporno.to",
        "rsfile.cc" => "rosefile.net",
        "wyslij-plik.pl" | "wrzucplik.pl" => "uploadfile.pl",
        "haberturk.com" => "video.haberturk.com",
        "barrons.com" | "allthingsd.com" => "wsj.com",
        s if s.starts_with("akwam.") => "ak.sv",
        _ => domain,
    }
}
pub(super) fn allowed(site: &str, h: &str) -> bool {
    ALL_DOMAINS
        .iter()
        .any(|d| primary(d) == site && on_domain(h, d))
        || match site {
            "wsj.com" => on_domain(h, "wsj.net") || h == "wsjvod-i.akamaihd.net",
            "researchgate.net" => on_domain(h, "rgstatic.net"),
            "web.de" => on_domain(h, "ui-portal.de"),
            "video.haberturk.com" => on_domain(h, "haberturk.tv") || on_domain(h, "htcdn.net"),
            _ => false,
        }
}

fn identify(u: &Url) -> Option<(&'static str, String)> {
    let host = u.host_str()?;
    let d = host.strip_prefix("www.").unwrap_or(host);
    let site = primary(ALL_DOMAINS.iter().copied().find(|s| *s == d)?);
    let path = &u[url::Position::BeforePath..url::Position::AfterQuery];
    let pattern = match site {
        "parteeey.de" => {
            return Some((
                site,
                if let Some(f) = u.fragment() {
                    first(rx!(r"^mulFile-([0-9]+)$"), f)?
                } else {
                    first(rx!(r"^/galerie/datei\?p=([0-9]+)$"), path)?
                }
                .to_owned(),
            ));
        }
        "researchgate.net" => {
            rx!(r"^/(?:publication/([0-9]+_[a-z0-9_-]+)|figure/([a-z0-9_-]+_[0-9]+))$")
        }
        "degoo.com" if host == "cloud.degoo.com" => {
            let c = rx!(r"^/share/([a-z0-9_-]+)\?ID=([0-9]+)$").captures(path)?;
            return Some((
                site,
                format!("{}_{}", c.get(1)?.as_str(), c.get(2)?.as_str()),
            ));
        }
        "simfileshare.net" => rx!(r"^/(?:download/)?([0-9]+)/?$"),
        "bitporno.to" => rx!(r"^/(?:\?v=|v/|embed/)([a-z0-9]+)$"),
        "rosefile.net" => rx!(r"^/(?:d/)?([a-z0-9]{10})(?:/[^/?]+\.html)?$"),
        "datpiff.com" => rx!(
            r#"^/([^<>"% ]*?-download(?:-track)?\.php\?id=[a-z0-9]+|mixtapes-detail\.php\?id=[0-9]+|.*?-mixtape\.[0-9]+\.html)$"#
        ),
        "biguz.net" => rx!(r"^/(?:watch\.php\?id=([0-9]+)|video/\?id=([0-9]+)&name=[a-z0-9-]+)$"),
        "aporntv.com" => rx!(r"^/(?:embed/([0-9]+)|video/[a-z0-9-]+-([0-9]+)\.html)$"),
        "ak.sv" => rx!(r"^/download/([a-z0-9]+)/[^/?]+$"),
        "zmags.com" if d == "viewer.zmags.com" => rx!(r"^/publication/([a-z0-9]+)$"),
        "uptoearn.xyz" => rx!(r"^/([a-z0-9]+)/file$"),
        "uploadfile.pl" => rx!(r"^/pokaz/([0-9]+)[^/?]+\.html$"),
        "web.de" => rx!(r"^/magazine/(.+)$"),
        "video.haberturk.com" if host == "video.haberturk.com" => {
            rx!(r"^/haber/video/[a-z0-9_-]+/([0-9]+)$")
        }
        "video.haberturk.com" if d == "haberturk.com" => {
            rx!(r"^/video/haber/izle/[a-z0-9_-]+/([0-9]+)$")
        }
        "wsj.com" if d == "allthingsd.com" => {
            rx!(r"^/video/\?video_id=([a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12})$")
        }
        "wsj.com" => rx!(r"^/video/[^/]+/([a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12})\.html$"),
        _ => return None,
    };
    let c = pattern.captures(path)?;
    Some((site, c.get(1).or_else(|| c.get(2))?.as_str().to_owned()))
}

pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || raw.contains('\\')
    {
        return Err(Error::InvalidUrl);
    }
    let (site, fid) = identify(&url).ok_or(Error::InvalidUrl)?;
    url.set_fragment(None);
    url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    match site {
        "parteeey.de" => {
            url = Url::parse(&format!("https://www.parteeey.de/galerie/datei?p={fid}"))
                .map_err(|_| Error::InvalidUrl)?;
        }
        "bitporno.to" => {
            url = Url::parse(&format!("https://www.bitporno.to/?v={fid}"))
                .map_err(|_| Error::InvalidUrl)?;
        }
        "rosefile.net" => url.set_path(&url.path().replacen("/d/", "/", 1)),
        "uploadfile.pl" => url
            .set_host(Some(
                if url.host_str().is_some_and(|h| h.starts_with("www.")) {
                    "www.uploadfile.pl"
                } else {
                    site
                },
            ))
            .map_err(|_| Error::InvalidUrl)?,
        _ => (),
    }
    let key = match site {
        "researchgate.net" | "datpiff.com" | "web.de" => url.to_string(),
        "wsj.com" => fid.clone(),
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
#[must_use]
pub fn site_host(url: &str) -> Option<&'static str> {
    Some(parse(url).ok()?.site)
}
pub fn canonical(url: &str) -> Result<String, Error> {
    Ok(parse(url)?.url.to_string())
}
pub fn link_id(url: &str) -> Result<String, Error> {
    Ok(parse(url)?.key)
}
