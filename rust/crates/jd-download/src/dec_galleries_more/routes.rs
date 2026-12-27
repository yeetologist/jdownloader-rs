use super::{Url, on_domain, rx};

pub const ALL_DOMAINS: &[&str] = &[
    "abbywinters.com",
    "abload.de",
    "ah-me.com",
    "animegalleries.net",
    "eroprofile.com",
    "ffetish.photos",
    "ffetish.video",
    "hotpic.cc",
    "hotpic.me",
    "imagevenue.com",
    "imagepond.net",
    "imgsrc.ru",
    "imgsrc.su",
    "imgsrc.ro",
    "spanking.photos",
    "parteeey.de",
    "pornpics.com",
    "pornpics.de",
    "postimages.org",
    "postimg.cc",
    "postlmg.cc",
    "urlgalleries.com",
    "urlgalleries.net",
    "sexhd.pics",
    "ashemaletube.com",
    "sxypix.com",
];

pub(super) fn allowed(h: &str) -> bool {
    ALL_DOMAINS.iter().any(|d| on_domain(h, d))
}

fn family(h: &str) -> Option<&'static str> {
    let d = ALL_DOMAINS.iter().copied().find(|d| on_domain(h, d))?;
    let prefix = h.strip_suffix(d)?;
    if !(matches!(prefix, "" | "www.")
        || (d.starts_with("ffetish.") && rx!(r"^[a-z0-9-]+\.$").is_match(prefix)))
    {
        return None;
    }
    Some(match d {
        "hotpic.me" => "hotpic.cc",
        "imgsrc.su" | "imgsrc.ro" => "imgsrc.ru",
        "pornpics.de" => "pornpics.com",
        "postimg.cc" | "postlmg.cc" => "postimages.org",
        "urlgalleries.net" => "urlgalleries.com",
        _ => d,
    })
}

#[must_use]
pub fn site_host(u: &Url) -> Option<&'static str> {
    if !matches!(u.scheme(), "http" | "https")
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return None;
    }
    let h = family(u.host_str()?)?;
    let p = u.path();
    let valid = match h {
        "abbywinters.com" => rx!(r"^/(?:[a-z0-9_-]+/){2}[a-z0-9_-]+(?:/images/stills)?$").is_match(p),
        "abload.de" => rx!(r"^/(?:gallery\.php\?key=[a-z0-9]+|browsegallery\.php\?gal=[a-z0-9]+&img=.+|image\.php\?img=[a-z0-9_.]+)$").is_match(&u[url::Position::BeforePath..url::Position::AfterQuery]),
        "ah-me.com" => rx!(r"^/pics/gallery/[0-9]+/[0-9]+/$").is_match(p),
        "animegalleries.net" => rx!(r"^/album/[0-9]+$").is_match(p),
        "eroprofile.com" => rx!(r"^/(?:m/(?:videos|photos)/albums?/)?[a-z0-9_-]+$").is_match(p),
        "ffetish.photos" | "ffetish.video" => rx!(r"^/[0-9]+[a-z0-9-]+\.html$").is_match(p),
        "hotpic.cc" => rx!(r"^/album/[a-z0-9]+$").is_match(p),
        "imagevenue.com" => rx!(r"^/GA[a-z0-9]+$").is_match(p),
        "imagepond.net" => rx!(r"^/(?:album|a)/[a-z0-9_.-]+$").is_match(p),
        "imgsrc.ru" => rx!(r"^/(?:main/.+|[^/]+/[0-9]+\.html)$").is_match(p),
        "spanking.photos" => rx!(r"^/(?:[0-9]+-[a-z0-9_-]+\.html|vfile/[a-z0-9]{12})$").is_match(p),
        "parteeey.de" => rx!(r"^/galerie/(?:uploads/)?[a-z0-9_-]+-[0-9]+$").is_match(p) && !u.fragment().is_some_and(|s| s.starts_with("mulFile-")),
        "pornpics.com" => rx!(r"^/galleries/[a-z0-9-]+-[0-9]+/?$").is_match(p),
        "postimages.org" => rx!(r"^/gallery/[a-z0-9]+$").is_match(p),
        "urlgalleries.com" => rx!(r"^/(?:dl?/[0-9]+/?|ft/img[0-9]+/[0-9]+/[a-z0-9]{12}.*|(?:[a-z]{2}/)?[a-z0-9_-]+/[0-9]+/[a-z0-9_-]+(?:/[^/]+)?/?)$").is_match(p),
        "sexhd.pics" => rx!(r"^/gallery/[a-z0-9-]+/[a-z0-9-]+/[a-z0-9-]+/?$").is_match(p),
        "ashemaletube.com" => rx!(r"^/pics/[0-9]+/[^/]+/?$").is_match(p),
        "sxypix.com" => rx!(r"^/(?:watch\?g=|w/)[a-f0-9]{32}$").is_match(&u[url::Position::BeforePath..url::Position::AfterQuery]),
        _ => false,
    };
    valid.then_some(h)
}

#[must_use]
pub fn is_container(u: &Url) -> bool {
    site_host(u).is_some()
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    let host = site_host(url)?;
    let mut u = url.clone();
    u.set_scheme("https").ok()?;
    u.set_fragment(None);
    if host == "sxypix.com"
        && let Some(hash) = url.query().and_then(|q| q.strip_prefix("g="))
    {
        u.set_path(&format!("/w/{hash}"));
    }
    if !matches!(host, "abload.de" | "imgsrc.ru" | "urlgalleries.com") {
        u.set_query(None);
    }
    Some(u)
}

#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    let u = canonical(url)?;
    let host = site_host(&u)?;
    Some(format!(
        "{host}://{}",
        u[url::Position::BeforePath..].trim_matches('/')
    ))
}
