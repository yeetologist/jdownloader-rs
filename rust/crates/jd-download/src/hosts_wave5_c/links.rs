use super::{Error, Url, first, on_domain, rx};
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
    "mooncloud.site",
    "incestflix.com" | "incestflix.org",
    "uflash.tv",
    "bdsmstreak.com",
    "titulky.com",
    "subsource.net",
    "10drives.com",
    "videq.com"
        | "videq.dev"
        | "videq.co"
        | "videq.tel"
        | "videq.mom"
        | "videym.pro"
        | "luluv.do"
        | "videqstream.com",
    "aki-h.com",
    "sproutvideo.com" | "vids.io",
    "eyny.com",
    "sledujteto.cz",
    "svt.se" | "svtplay.se",
    "superporn.com",
    "romulation.org" | "romulation.net",
    "mydaddy.cc"
);
pub(super) fn allowed(site: &str, h: &str) -> bool {
    pages(site)(h) || (site == "videq.com" && on_domain(h, "video-src.com"))
}
pub(super) fn navigation(site: &str) -> fn(&str) -> bool {
    if site == "videq.com" {
        |h| allowed("videq.com", h)
    } else {
        pages(site)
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
            "mooncloud.site" => format!("mooncloud_site://{}", self.fid),
            "romulation.org" | "svt.se" | "sproutvideo.com" => self.fid.clone(),
            _ => format!("{}://{}", self.site, self.fid),
        }
    }
}
fn path_id(site: &str, path: &str) -> Option<String> {
    let re = match site {
        "mooncloud.site" => rx!(r"^/download\?id=([a-z0-9]+)&site=.+$"),
        "incestflix.com" => rx!(r"^/watch/([a-z0-9_-]+)$"),
        "uflash.tv" => rx!(r"^/video/([0-9]+)$"),
        "bdsmstreak.com" => rx!(r"^/video/([0-9]+)(?:/[a-z0-9-]+)?$"),
        "titulky.com" => rx!(r"^/idown\.php\?R=[0-9]+&titulky=([0-9]+)(?:&.*)?$"),
        "subsource.net" => rx!(r"^/subtitle/([a-z0-9_-]+/[a-z0-9_-]+/[0-9]+)$"),
        "10drives.com" => rx!(r"^/b/([a-z0-9]{10,})$"),
        "videq.com" => rx!(r"^/d/([a-z0-9]{12})$"),
        "aki-h.com" => rx!(r"^/(?:watch|videos)/([a-z0-9]+)/?$"),
        "eyny.com" => rx!(r"^/watch\?v=([a-z0-9_-]+)$"),
        "sledujteto.cz" => rx!(r"^/file/([0-9]+)/[a-z0-9_-]+\.html/?$"),
        "superporn.com" if path.starts_with("/embed/") => rx!(r"^/embed/([0-9]+)$"),
        "superporn.com" => rx!(r"^/(?:[a-z]{2}/)?video/([a-z0-9_-]+)$"),
        "romulation.org" => rx!(r"^/rom/([^/]+/[^/]+)$"),
        "mydaddy.cc" => rx!(r"^/video/([a-z0-9]+)$"),
        _ => return None,
    };
    let fid = first(re, path)?;
    Some(if site == "subsource.net" {
        fid.replace('/', "_")
    } else {
        fid.into()
    })
}
fn parse(raw: &str) -> Option<Link> {
    let mut url = Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "https" | "http")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    url.set_scheme("https").ok()?;
    url.set_fragment(None);
    let h = url.host_str()?;
    let domain = ALL_DOMAINS.iter().find(|d| on_domain(h, d))?;
    let site = primary(domain)?;
    let prefix = h.strip_suffix(domain)?;
    let mut path = url.path().to_owned();
    let valid = match *domain {
        "sproutvideo.com" => {
            prefix == "videos." && rx!(r"^/embed/[a-f0-9]{18}/[a-f0-9]{16}$").is_match(&path)
        }
        "vids.io" => {
            rx!(r"^[a-z0-9_]+\.$").is_match(prefix)
                && rx!(r"^/videos/[a-f0-9]{18}$").is_match(&path)
        }
        "eyny.com" => rx!(r"^(?:[a-z0-9_]+\.)?$").is_match(prefix),
        _ => matches!(prefix, "" | "www."),
    };
    if !valid {
        return None;
    }
    if !matches!(site, "sproutvideo.com" | "eyny.com" | "svt.se") {
        url.set_host(Some(site)).ok()?;
    }
    if !matches!(
        site,
        "titulky.com" | "mooncloud.site" | "eyny.com" | "svt.se"
    ) {
        url.set_query(None);
    }
    if site == "svt.se" || site == "sproutvideo.com" {
        return (path.len() > 1).then(|| Link {
            site,
            fid: url.to_string(),
            url,
        });
    }
    if site == "bdsmstreak.com" && path.starts_with("/embed/") {
        path = format!("/video/{}", first(rx!(r"^/embed/([0-9]+)$"), &path)?);
    } else if site == "videq.com" {
        path = path.replacen("/e/", "/d/", 1);
    }
    url.set_path(&path);
    if let Some(q) = url.query() {
        path.push('?');
        path.push_str(q);
    }
    Some(Link {
        site,
        fid: path_id(site, &path)?,
        url,
    })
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
