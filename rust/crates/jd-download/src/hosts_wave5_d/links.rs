use super::{Error, Url, first, on_domain, rx};

pub const ALL_DOMAINS: &[&str] = &[
    "dzen.ru",
    "zen.yandex.ru",
    "playvids.com",
    "pornflip.com",
    "playviddecrypted.com",
    "pornlib.com",
    "pdfdrive.com",
    "onf.ca",
    "nfb.ca",
    "mods.to",
    "tokyomotion.net",
    "osakamotion.net",
    "muchohentai.com",
    "megawrzuta.pl",
    "pimpandhost.com",
    "av-th.xyz",
    "loadx.ws",
    "listal.com",
    "mais.uol.com.br",
    "sendvid.com",
    "jianguoyun.com",
    "jianguoyundecrypted.com",
    "5sing.kugou.com",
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
            "dzen.ru" => on_domain(h, "zen.yandex.ru"),
            "playvids.com" | "pornflip.com" => {
                on_domain(h, "playvids.com") || on_domain(h, "pornflip.com")
            }
            "mais.uol.com.br" => on_domain(h, "uol.com.br") || on_domain(h, "uol.com"),
            "5sing.kugou.com" => on_domain(h, "kugou.com") || on_domain(h, "kgimg.com"),
            "jianguoyun.com" => on_domain(h, "nutstore.net"),
            "sendvid.com" => on_domain(h, "sendvidcdn.com"),
            _ => false,
        }
}

fn identify(url: &Url) -> Option<(&'static str, &str)> {
    let host = url.host_str()?;
    let path = url.path();
    let base = host.strip_prefix("www.").unwrap_or(host);
    let site = match host {
        "downloads.muchohentai.com" => "muchohentai.com",
        "player.mais.uol.com.br" if path == "/" => {
            return Some((
                "mais.uol.com.br",
                first(rx!(r"^mediaId=([0-9]+)&type=video$"), url.query()?)?,
            ));
        }
        _ if rx!(r"^[a-z0-9_]+\.pimpandhost\.com$").is_match(host) => "pimpandhost.com",
        _ if base == "muchohentai.com" => return None,
        _ if base == "zen.yandex.ru" => "dzen.ru",
        _ => ALL_DOMAINS.iter().copied().find(|d| *d == base)?,
    };
    let pattern = match site {
        "dzen.ru" => rx!(r"^/video/watch/([a-f0-9]{24})$"),
        "playvids.com" | "pornflip.com" => {
            return Some((
                site,
                first(
                    rx!(r"^/(?:[a-z]{2}/)?(?:v|watch|embed)/([a-z0-9_-]+)$"),
                    path,
                )
                .or_else(|| first(rx!(r"^/(?:[a-z]{2}/)?([a-z0-9_-]+)/[a-z0-9_-]+$"), path))?,
            ));
        }
        "playviddecrypted.com" | "jianguoyundecrypted.com"
            if host == base && url.scheme() == "http" =>
        {
            rx!(r"^/([0-9]+)$")
        }
        "pornlib.com" => rx!(r"^/video/[a-z0-9-]+-([0-9]+)$"),
        "pdfdrive.com" => rx!(r"^/[a-z0-9-]+-[ed]([0-9]+)\.html$"),
        "onf.ca" | "nfb.ca" => rx!(r"^/film/([a-z0-9_-]+)/?$"),
        "mods.to" => rx!(r"^/([a-z0-9]{10,})$"),
        "tokyomotion.net" | "osakamotion.net" if path.starts_with("/embed/") => {
            rx!(r"^/embed/([a-f0-9]{20})$")
        }
        "tokyomotion.net" | "osakamotion.net" => rx!(r"^/video/([0-9]+)(?:/[^/]+)?$"),
        "muchohentai.com" => rx!(r"^/wp-content/uploads/([^/]+/[^/]+/[^/]+)$"),
        "megawrzuta.pl" if path.starts_with("/download/") => {
            rx!(r"^/download/([a-f0-9]{32})\.html$")
        }
        "megawrzuta.pl" => rx!(r"^/(?:[a-z]{2}/)?([a-z0-9]{8,})$"),
        "pimpandhost.com" if path.starts_with("/index.") => {
            rx!(r"^/index\.php/image/([0-9]+)-[a-z]+\.html$")
        }
        "pimpandhost.com" => rx!(r"^/image/(?:show/id/)?([0-9]+)$"),
        "av-th.xyz" | "loadx.ws" => rx!(r"^/video/([a-f0-9]{32})$"),
        "listal.com" => rx!(r"^/viewimage/([0-9]+)$"),
        "mais.uol.com.br" => rx!(r"^/view/([0-9]+|[a-z0-9]+/[a-z0-9-]+)$"),
        "sendvid.com" => rx!(r"^/(?:embed/)?([a-z0-9]+)$"),
        "jianguoyun.com" if url.fragment().is_none() => rx!(r"^/p/([a-z0-9_-]+)$"),
        "5sing.kugou.com" => rx!(r"^/[fy]c/([0-9]+)\.html$"),
        _ => return None,
    };
    Some((site, first(pattern, path)?))
}

pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || url.password().is_some()
        || !url.username().is_empty()
        || raw.contains('\\')
    {
        return Err(Error::InvalidUrl);
    }
    let (site, id) = identify(&url).ok_or(Error::InvalidUrl)?;
    let fid = id.to_owned();
    let placeholder = site.ends_with("decrypted.com");
    url.set_fragment(None);
    if url.host_str() != Some("player.mais.uol.com.br") {
        url.set_query(None);
    }
    if !placeholder {
        url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    }
    if site == "pdfdrive.com" {
        url.set_host(Some("www.pdfdrive.com"))
            .map_err(|_| Error::InvalidUrl)?;
        let path = url
            .path()
            .replace(&format!("-d{fid}.html"), &format!("-e{fid}.html"));
        url.set_path(&path);
    }
    if site == "dzen.ru" {
        url.set_host(Some(site)).map_err(|_| Error::InvalidUrl)?;
    }
    let key = match site {
        "jianguoyun.com" => format!("jianguoyun_com://file/folderid{fid}/relPath%2F"),
        "5sing.kugou.com"
        | "playviddecrypted.com"
        | "jianguoyundecrypted.com"
        | "playvids.com"
        | "pornflip.com" => url.to_string(),
        "mais.uol.com.br" if fid.contains('/') => url.to_string(),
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
