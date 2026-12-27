use super::{Error, Url, first, on_domain, rx};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};

macro_rules! domains {
    ($($primary:literal $(| $alias:literal)*),+) => {
        pub const ALL_DOMAINS:&[&str]=&[$($primary,$($alias,)*)+];
        pub(super) fn pages(site:&str)->fn(&str)->bool {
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
    "music.163.com",
    "flyfile.app",
    "pornhost.com",
    "scribd.com",
    "filemirage.com",
    "upskirt.tv",
    "jumploads.com" | "goloady.com",
    "cloudfam.io",
    "linkbox.to" | "linkbox.zone" | "sharezweb.com" | "linkbox.cloud" | "linkbox.fun" | "lbx.mobi",
    "upclouds.to",
    "furaffinity.net",
    "bbupload.to" | "bbupload.cc" | "bbupload.com",
    "zincdrive.com" | "zdrive.to",
    "loadme.cc",
    "jioupload.com" | "jioupload.xyz" | "zoroly.lol" | "ajdown.space" | "domesy.lol",
    "bigshare.io"
);

pub(super) fn allowed(site: &str, h: &str) -> bool {
    pages(site)(h)
        || match site {
            "music.163.com" => on_domain(h, "music.126.net"),
            "furaffinity.net" => on_domain(h, "facdn.net"),
            _ => false,
        }
}

pub(super) struct Link {
    pub site: &'static str,
    pub fid: String,
    pub url: Url,
}
impl Link {
    pub fn id(&self) -> String {
        if self.site == "music.163.com" {
            self.fid.clone()
        } else {
            format!("{}://{}", self.site, self.fid)
        }
    }
}

fn path_id<'a>(site: &str, path: &'a str) -> Option<&'a str> {
    let re = match site {
        "music.163.com" => rx!(r"^/(?:song|mv)\?id=([0-9]+)$"),
        "flyfile.app" => rx!(r"^/v/([a-z0-9]{10,})/?$"),
        "pornhost.com" => rx!(r"^/([0-9]+(?:/[0-9]+\.html)?)/?$"),
        "scribd.com" => rx!(r"^/(?:doc|document|book|embeds|read)/([0-9]+)(?:/[a-z0-9_-]+)?/?$"),
        "filemirage.com" => rx!(r"^/file/([a-z0-9]{8})$"),
        "upskirt.tv" => rx!(r"^/play/([0-9]+)(?:/[a-z0-9-]+)?/?$"),
        "jumploads.com" => rx!(r"^/file/([a-z0-9_-]+)(?:/[^/]+)?/?$"),
        "cloudfam.io" => rx!(r"^/([a-z0-9]{8,})$"),
        "linkbox.to" => rx!(r"^/(?:file|f-detail)/([a-z0-9]+(?:={1,2}0)?)$"),
        "upclouds.to" => rx!(r"^/s/([a-z0-9-]+-[a-f0-9]{6,})$"),
        "furaffinity.net" => rx!(r"^/view/([0-9]+)/?$"),
        "bbupload.to" => rx!(r"^/download\?v=([a-z0-9]{8})$"),
        "zincdrive.com" => rx!(r"^/([a-z0-9]{12})$"),
        "loadme.cc" => rx!(r"^/file/([a-f0-9]{20})/?$"),
        "jioupload.com" => rx!(r"^/([a-z0-9]{10,})$"),
        "bigshare.io" => rx!(r"^/watch/([0-9]+)$"),
        _ => return None,
    };
    first(re, path)
}

fn host(h: &str) -> Option<&'static str> {
    let domain = ALL_DOMAINS.iter().find(|d| on_domain(h, d))?;
    let site = primary(domain)?;
    let prefix = h.strip_suffix(domain)?;
    let valid = match site {
        "bbupload.to" => prefix == "download.",
        "linkbox.to" => rx!(r"^(?:(?:www|[a-z]{2})\.)?$").is_match(prefix),
        "scribd.com" => rx!(r"^(?:[a-z0-9]+\.)?$").is_match(prefix),
        _ => matches!(prefix, "" | "www."),
    };
    valid.then_some(site)
}

fn linkbox(raw: &str) -> Option<(String, String)> {
    if raw.starts_with("fp") {
        return Some((raw.into(), format!("{}0", STANDARD.encode(raw))));
    }
    let code = raw.get(..raw.len().checked_sub(1)?)?;
    let bytes = STANDARD
        .decode(code)
        .or_else(|_| STANDARD_NO_PAD.decode(code))
        .ok()?;
    let fid = String::from_utf8(bytes).ok()?;
    rx!(r"^[a-z0-9_-]+$")
        .is_match(&fid)
        .then(|| (fid, raw.into()))
}

fn parse(raw: &str) -> Option<Link> {
    let url = Url::parse(raw).ok()?;
    if let Some(fid) = first(rx!(r"^decrypted://music\.163\.comcover([0-9]+)$"), raw) {
        return Some(Link {
            site: "music.163.com",
            fid: fid.into(),
            url,
        });
    }
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let site = host(url.host_str()?)?;
    let mut path = url.path().to_owned();
    if site == "music.163.com" && path == "/" {
        path = url.fragment()?.into();
    } else if matches!(site, "music.163.com" | "bbupload.to") {
        path.push('?');
        path.push_str(url.query()?.split('&').next()?);
    } else if site == "pornhost.com" && path.starts_with("/embed/") {
        path = format!("/{}", first(rx!(r"^/embed/([0-9]+)/?$"), &path)?);
    } else if site == "upclouds.to" && (url.query().is_some() || url.fragment().is_some()) {
        return None;
    }
    let mut fid = path_id(site, &path)?.to_owned();
    let domain = match site {
        "linkbox.to" => {
            let (internal, public) = linkbox(&fid)?;
            fid = internal;
            path = format!("/f-detail/{public}");
            "www.linkbox.to"
        }
        "bbupload.to" => "download.bbupload.to",
        "scribd.com" | "furaffinity.net" => url.host_str()?,
        _ => site,
    };
    let url = Url::parse(&format!("https://{domain}{path}")).ok()?;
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
