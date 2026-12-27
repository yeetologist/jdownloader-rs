use super::{Error, Url, first, on_domain, rx, validate};
pub const ALL_DOMAINS: &[&str] = &[
    "hotscope.tv",
    "hshop.erista.me",
    "fux.com",
    "4tube.com",
    "anyhentai.com",
    "hdpussy.xxx",
    "girlshare.ro",
    "fstore.biz",
    "uploadfree.info",
    "2speed.net",
    "zzup.com",
    "filetransfer.io",
    "eltrecetv.com.ar",
    "directupload.eu",
    "directupload.net",
    "dosya.tc",
    "cehennempass.pw",
    "cnet.com",
    "hostuje.net",
    "hqwo.cc",
];

fn primary(h: &str) -> Option<&'static str> {
    let d = h.strip_prefix("www.").unwrap_or(h);
    match d {
        "download.cnet.com" => Some("cnet.com"),
        "cnet.com" => None,
        "uploadfree.info" | "2speed.net" => Some("fstore.biz"),
        "directupload.net" => Some("directupload.eu"),
        _ if h == "m.4tube.com" => Some("4tube.com"),
        _ if rx!(r"^[a-z0-9_]+\.anyhentai\.com$").is_match(h) => Some("anyhentai.com"),
        "anyhentai.com" => None,
        _ => ALL_DOMAINS.iter().copied().find(|site| {
            *site == d
                || matches!(*site, "girlshare.ro" | "hostuje.net" | "dosya.tc")
                    && on_domain(h, site)
                    && rx!(r"^[a-z0-9_.]+$").is_match(h)
        }),
    }
}
pub(super) fn allowed(site: &str, h: &str) -> bool {
    on_domain(h, site)
        || match site {
            "hshop.erista.me" => rx!(r"^download[0-9]+\.erista\.me$").is_match(h),
            "eltrecetv.com.ar" => on_domain(h, "vodgc.net"),
            "directupload.eu" => on_domain(h, "directupload.net"),
            _ => false,
        }
}
pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub key: String,
    pub fid: String,
}
fn identify(site: &str, u: &Url) -> Option<String> {
    let p = u.path();
    let q = &u[url::Position::BeforePath..url::Position::AfterQuery];
    let re = match site {
        "hotscope.tv" => {
            if let Some(id) = first(rx!(r"^/video/([a-z0-9]+)$"), p) {
                return Some(id.into());
            }
            let c = rx!(r"^/([a-z0-9_]+)/([0-9]+)$").captures(p)?;
            return Some(format!("{}_{}", c.get(1)?.as_str(), c.get(2)?.as_str()));
        }
        "hshop.erista.me" => {
            return first(rx!(r"^/(?:landing(?:\.html)?\?id=|t/)([0-9]+)$"), q).map(str::to_owned);
        }
        "fux.com" => rx!(r"^/(?:videos?|embed)/([0-9]+)/?[a-z0-9_-]*$"),
        "4tube.com" if u.host_str() == Some("m.4tube.com") => {
            rx!(r"^/videos/([0-9]+)/?[a-z0-9_-]*$")
        }
        "4tube.com" => rx!(r"^/(?:videos|embed)/([0-9]+)/?[a-z0-9_-]*$"),
        "anyhentai.com" => rx!(r"^/([^/]+)\.mp4$"),
        "hdpussy.xxx" => rx!(r"^/video/([a-f0-9]{32})/?$"),
        "girlshare.ro" => rx!(r"^/([0-9.]+)$"),
        "fstore.biz" => rx!(r"^/file/([a-z0-9]{12})$"),
        "zzup.com" => rx!(r"^/viewimage/[^/]+/[^/]+/[^/]+/([a-z0-9-]+)\.html$"),
        "filetransfer.io" => rx!(r"^/data-package/([a-z0-9]+)$"),
        "eltrecetv.com.ar" if p.len() > 2 => rx!(r"([0-9]+)/?$"),
        "directupload.eu" => rx!(r"^/file/d/([0-9]+)/[a-z0-9_-]+\.htm$"),
        "dosya.tc" if !rx!(r"^/index").is_match(p) => rx!(r"^/(.+)\.html$"),
        "cehennempass.pw" => rx!(r"^/download/([a-z0-9]{12,})$"),
        "cnet.com" => rx!(r"^/[a-z0-9_-]+/[a-z0-9_-]+-([0-9]+)\.html$"),
        "hostuje.net" => return first(rx!(r"^/file\.php\?id=([a-z0-9]+)$"), q).map(str::to_owned),
        "hqwo.cc" => rx!(r"^/player/([a-f0-9]{32})$"),
        _ => return None,
    };
    first(re, p).map(str::to_owned)
}
pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https") || url.port().is_some() {
        return Err(Error::InvalidUrl);
    }
    url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    url.set_fragment(None);
    let h = url.host_str().ok_or(Error::InvalidUrl)?;
    let site = primary(h).ok_or(Error::InvalidUrl)?;
    let fid = identify(site, &url).ok_or(Error::InvalidUrl)?;
    let host = match site {
        "directupload.eu" if h.starts_with("www.") => "www.directupload.eu",
        "directupload.eu" | "fstore.biz" => site,
        "4tube.com" if url.path() == format!("/embed/{fid}") => "www.4tube.com",
        "4tube.com" if h == "m.4tube.com" => site,
        _ => h,
    }
    .to_owned();
    url.set_host(Some(&host)).map_err(|_| Error::InvalidUrl)?;
    validate(site, &url)?;
    if site == "4tube.com" && url.path() == format!("/embed/{fid}") {
        url.set_path(&format!("/videos/{fid}/dummytext"));
    } else if site == "fux.com" {
        url.set_path(&url.path().replacen("/embed/", "/video/", 1));
    }
    if !matches!(site, "anyhentai.com" | "hostuje.net" | "hshop.erista.me") {
        url.set_query(None);
    }
    let key = if site == "dosya.tc" {
        raw.to_owned()
    } else {
        format!("{site}://{fid}")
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
