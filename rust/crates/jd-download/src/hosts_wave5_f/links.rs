use super::{Error, Url, first, on_domain, rx};

pub const ALL_DOMAINS: &[&str] = &[
    "animegg.org",
    "dlupload.com",
    "khabarbabal.online",
    "dlsharefile.com",
    "epubbooks.com",
    "francetelevisions.fr",
    "wikifortio.com",
    "imgbank.cz",
    "anon.services",
    "zoom.us",
    "zoom.com",
    "realgfporn.com",
    "teenpornocity.com",
    "literotica.com",
    "whatboyswant.com",
    "yourfilestore.com",
    "vidguard.to",
    "vid-guard.com",
    "vgfplay.com",
    "vgembed.com",
    "v6embed.xyz",
    "vembed.net",
    "bembed.net",
    "listeamed.net",
    "moflix-stream.day",
    "xfree.com",
    "rutube.ru",
];

fn primary(h: &str) -> Option<&'static str> {
    Some(match h {
        "khabarbabal.online" | "dlsharefile.com" => "dlupload.com",
        "zoom.com" => "zoom.us",
        "vid-guard.com" | "vgfplay.com" | "vgembed.com" | "v6embed.xyz" | "vembed.net"
        | "bembed.net" | "listeamed.net" | "moflix-stream.day" => "vidguard.to",
        _ => ALL_DOMAINS.iter().copied().find(|d| *d == h)?,
    })
}
pub(super) fn allowed(site: &str, h: &str) -> bool {
    ALL_DOMAINS
        .iter()
        .any(|d| primary(d) == Some(site) && on_domain(h, d))
        || match site {
            "francetelevisions.fr" => {
                h == "k7.ftven.fr"
                    || on_domain(h, "francetv.fr")
                    || h == "hdfauthftv-a.akamaihd.net"
            }
            "zoom.us" => on_domain(h, "zoomcdn.net"),
            _ => false,
        }
}
pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub key: String,
    pub fid: String,
}
fn domain(h: &str) -> Option<&'static str> {
    if h == "francetelevisionsdecrypted" {
        return Some("francetelevisions.fr");
    }
    if rx!(r"^(?:[a-z0-9-]+\.)?zoom\.(?:us|com)$").is_match(h) {
        return Some("zoom.us");
    }
    if rx!(r"^(?:[a-z0-9_]+\.)?literotica\.com$").is_match(h) {
        return Some("literotica.com");
    }
    primary(h.strip_prefix("www.").unwrap_or(h)).filter(|s| *s != "francetelevisions.fr")
}
fn identity(site: &str, u: &Url) -> Option<String> {
    let re = match site {
        "animegg.org" => rx!(r"^/(embed/[0-9]+|[a-z0-9_-]+episode-[0-9]+)$"),
        "dlupload.com" => rx!(r"^/(?:Download/)?file(?:Detail)?/([a-z0-9]+)$"),
        "epubbooks.com" => rx!(r"^/downloads/([0-9]+)$"),
        "francetelevisions.fr" if u.scheme() == "http" => rx!(r"^/([a-z0-9_-]+@[a-z0-9_-]+)$"),
        "wikifortio.com" => rx!(r"^/([0-9]+)/$"),
        "imgbank.cz" => rx!(r"^/image/([a-z0-9]+)$"),
        "anon.services" => {
            return first(
                rx!(r"^/(?:download|file)/([a-f0-9-]{32,})(?:/.*)?$"),
                u.path(),
            )
            .map(str::to_ascii_lowercase);
        }
        "zoom.us" => rx!(r"^/rec/(?:play|share)/([a-z0-9_.-]+)$"),
        "realgfporn.com" => rx!(r"^/videos/[a-z0-9_%.\-]+-([0-9]+)\.html$"),
        "teenpornocity.com" => rx!(r"^/video/([a-f0-9]+)/$"),
        "literotica.com" => rx!(r"^/s/([a-z0-9-]+)$"),
        "whatboyswant.com" => rx!(
            r"^/(?:babes/[a-z0-9_-]+/|(?:car|movies)/show/|videos/[a-z0-9_-]+/[a-z0-9_-]+-)([0-9]+)$"
        ),
        "yourfilestore.com" => rx!(r"^/download/([0-9]+)/[^/]+\.html$"),
        "vidguard.to" => rx!(r"^/[dev]/([a-z0-9]+)$"),
        "xfree.com" if u.path() == "/video" => {
            return first(rx!(r"^id=([0-9]+)(?:&|$)"), u.query()?).map(str::to_owned);
        }
        "rutube.ru" => rx!(r"^/video/([a-f0-9]{32})/?$"),
        _ => return None,
    };
    first(re, u.path()).map(str::to_owned)
}
pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    if !matches!(url.scheme(), "https" | "http")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(Error::InvalidUrl);
    }
    url.set_fragment(None);
    let site = url.host_str().and_then(domain).ok_or(Error::InvalidUrl)?;
    let fid = identity(site, &url).ok_or(Error::InvalidUrl)?;
    let key = match site {
        "animegg.org" | "francetelevisions.fr" | "wikifortio.com" => url.to_string(),
        _ => format!("{site}://{fid}"),
    };
    if site != "francetelevisions.fr" {
        url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    }
    if matches!(
        site,
        "dlupload.com" | "vidguard.to" | "anon.services" | "rutube.ru"
    ) {
        url.set_host(Some(site)).map_err(|_| Error::InvalidUrl)?;
        match site {
            "dlupload.com" => url.set_path(&format!("/FileDetail/{fid}")),
            "anon.services" => url.set_path(&format!("/file/{fid}")),
            "rutube.ru" => url.set_path(&format!("/video/{fid}")),
            _ => {}
        }
        let param = match site {
            "anon.services" => "file_pw",
            "rutube.ru" => "p",
            _ => "",
        };
        let value = url
            .query_pairs()
            .find(|(k, _)| !param.is_empty() && k == param)
            .map(|(_, v)| v.into_owned());
        url.set_query(None);
        if let Some(v) = value {
            url.query_pairs_mut().append_pair(param, &v);
        }
    }
    Ok(Link {
        site,
        url,
        key,
        fid,
    })
}
#[must_use]
pub fn is_file(url: &str) -> bool {
    parse(url).is_ok()
}
pub fn canonical(url: &str) -> Result<String, Error> {
    Ok(parse(url)?.url.into())
}
pub fn link_id(url: &str) -> Result<String, Error> {
    Ok(parse(url)?.key)
}
#[must_use]
pub fn site_host(url: &str) -> Option<&'static str> {
    parse(url).ok().map(|l| l.site)
}
