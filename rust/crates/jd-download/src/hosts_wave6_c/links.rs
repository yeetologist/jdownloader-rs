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
    "javhd.com",
    "gettr.com",
    "c-span.org",
    "cracked.com",
    "lulacloud.com",
    "drtuber.com",
    "dbree.org" | "dbree.me",
    "imgsrc.ru" | "decryptedimgsrc.ru",
    "thotporn.tv",
    "empflix.com",
    "rtbf.be" | "rtbf.bedecrypted",
    "yuvutu.com",
    "otaku-attitude.net",
    "flyfiles.net",
    "swiftload.io",
    "wallhaven.cc" | "whvn.cc"
);
pub(super) fn pages(site: &str) -> fn(&str) -> bool {
    match site {
        "imgsrc.ru" => |h| on_domain(h, "imgsrc.ru"),
        "rtbf.be" => |h| on_domain(h, "rtbf.be"),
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
            "flyfiles.net" => format!("flyfilesnet://{}", self.fid),
            "c-span.org" | "rtbf.be" | "yuvutu.com" => self.url.to_string(),
            "drtuber.com" if !rx!(r"/(?:embed|video)/[0-9]+$").is_match(self.url.path()) => {
                self.url.to_string()
            }
            "javhd.com" if self.fid.is_empty() => self.url.to_string(),
            _ => format!("{}://{}", self.site, self.fid),
        }
    }
}
fn path_id(site: &str, path: &str) -> Option<String> {
    let re = match site {
        "javhd.com" if rx!(r"^/[a-z]{2}/studio/room/[^/]+/video/[\w-]+$").is_match(path) => {
            return Some(
                first(rx!(r"/video/([0-9]+)"), path)
                    .or_else(|| first(rx!(r"([0-9]+)$"), path))
                    .unwrap_or_default()
                    .into(),
            );
        }
        "javhd.com" if path.contains('?') => rx!(r"^/[a-z]{2}/tourjoin\?id=([0-9]+)$"),
        "javhd.com" => rx!(r"^/[a-z]{2}/(?:id/|video/)([0-9]+)(?:/[a-z0-9-]+)?$"),
        "gettr.com" => rx!(r"^/streaming/([a-z0-9]+)$"),
        "c-span.org" => rx!(r"^/video/\?[0-9]+(?:-[0-9]+)?/([a-z0-9-]+)$"),
        "cracked.com" => rx!(r"^/video_([0-9]+)_[a-z0-9-]+\.html$"),
        "lulacloud.com" => rx!(r"^/d/([a-z0-9]+)-[^/?]*$"),
        "drtuber.com" if path.starts_with("/embed/") => rx!(r"^/embed/([0-9]+)$"),
        "drtuber.com" => rx!(r"^/video/([0-9]+)[a-z0-9_-]*$"),
        "dbree.org" => rx!(r"^/v/([a-z0-9]+)$"),
        "imgsrc.ru" => rx!(r"^/[^/?]+/([0-9]+)\.html(?:\?pwd=[a-z0-9]{32})?$"),
        "thotporn.tv" => rx!(r"^/([^/?]+)/(?:photo|video)/[0-9]+$"),
        "empflix.com" => rx!(r"^/[a-z0-9-]+/[a-z0-9-]+/video([0-9]+)$"),
        "rtbf.be" => rx!(r"^/([0-9]+)$"),
        "yuvutu.com" if path.starts_with("/video/") => rx!(r"^/video/([0-9]+)(?:/[a-z0-9_-]+)?$"),
        "yuvutu.com" => rx!(r"^/modules\.php\?name=Video&op=view&video_id=([0-9]+)$"),
        "otaku-attitude.net" => rx!(r"^/launch-download-1-([0-9]+-ddl-[0-9]+)\.html$"),
        "flyfiles.net" => rx!(r"^/([a-z0-9]{10})$"),
        "swiftload.io" => rx!(r"^/[dev]/([a-z0-9]+)$"),
        "wallhaven.cc" => rx!(r"^/w/([a-z0-9]+)$"),
        _ => return None,
    };
    let id = first(re, path)?;
    Some(if site == "otaku-attitude.net" {
        id.replace("-ddl-", "_")
    } else {
        id.to_owned()
    })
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
    url.set_fragment(None);
    let host = url.host_str()?.to_owned();
    let domain = ALL_DOMAINS.iter().find(|d| on_domain(&host, d))?;
    let site = primary(domain)?;
    let prefix = host.strip_suffix(domain)?;
    if site == "rtbf.be" {
        if host != "rtbf.bedecrypted" || url.scheme() != "http" {
            return None;
        }
    } else {
        url.set_scheme("https").ok()?;
    }
    let path = &url[url::Position::BeforePath..];
    let fid = match (site, prefix) {
        ("empflix.com", "player.") => first(rx!(r"^/video/([0-9]+)$"), path)?.into(),
        ("wallhaven.cc", "w.") => {
            first(rx!(r"^/full/[^/?]+/wallhaven-([a-z0-9]+)\.jpg$"), path)?.into()
        }
        ("wallhaven.cc", "th.") => {
            let caps = rx!(r"^/small/([^/?]+)/([a-z0-9]+)\.jpg$").captures(path)?;
            let id = caps.get(2)?.as_str().to_owned();
            url = Url::parse(&format!(
                "https://w.wallhaven.cc/full/{}/wallhaven-{id}.jpg",
                caps.get(1)?.as_str()
            ))
            .ok()?;
            id
        }
        ("wallhaven.cc", "") if host == "whvn.cc" && !path.starts_with("/w/") => {
            let id = first(rx!(r"^/([a-z0-9]+)$"), path)?.to_owned();
            url = Url::parse(&format!("https://wallhaven.cc/w/{id}")).ok()?;
            id
        }
        ("imgsrc.ru" | "rtbf.be", p) if !p.is_empty() => return None,
        ("drtuber.com", "m.") | (_, "" | "www.") => path_id(site, path)?,
        _ => return None,
    };
    match site {
        "imgsrc.ru" => url.set_host(Some(site)).ok()?,
        "drtuber.com" => {
            if prefix == "m." {
                url.set_host(Some(site)).ok()?;
            }
            url.set_path(&url.path().to_ascii_lowercase());
        }
        "swiftload.io" => url = Url::parse(&format!("https://swiftload.io/d/{fid}")).ok()?,
        _ => (),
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
