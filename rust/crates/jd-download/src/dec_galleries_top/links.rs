use super::{Url, on_domain, rx};

pub const ALL_DOMAINS: &[&str] = &[
    "imgur.com",
    "cyberdrop.cr",
    "cyberdrop.me",
    "cyberdrop.to",
    "cyberdrop.cc",
    "cyberdrop.ch",
    "erome.com",
    "turbo.cr",
    "turbovid.cr",
    "saint.to",
    "saint2.su",
    "saint2.cr",
    "goonbox.cr",
    "jpg6.su",
    "jpg7.cr",
    "jpg5.su",
    "jpg4.su",
    "jpg3.su",
    "jpg2.su",
    "jpg1.su",
    "jpeg.pet",
    "jpg.pet",
    "jpg.fishing",
    "jpg.fish",
    "jpg.church",
    "putmega.com",
    "imagebam.com",
    "imgbox.com",
    "pixhost.cc",
    "pixhost.to",
    "pixho.st",
    "workingproxy.link",
    "imagetwist.com",
    "imx.to",
    "turboimagehost.com",
    "turboimagehost.net",
    "turboimg.net",
    "pimpandhost.com",
    "up2img.com",
    "photobucket.com",
    "imgdrive.net",
    "imgadult.com",
    "imgwallet.com",
    "imgtaxi.com",
    "acidimg.cc",
    "erocurves.com",
    "xxxporn.pics",
    "fapcat.com",
    "babesource.com",
    "sexygirlspics.com",
    "pichunter.com",
    "nastypornpics.com",
    "viewgals.com",
    "commons.wikimedia.org",
    "wallpaperscraft.com",
    "pixabay.com",
];

fn primary(domain: &'static str) -> &'static str {
    match domain {
        "turbo.cr" | "turbovid.cr" | "saint.to" | "saint2.su" | "saint2.cr" => "turbo.cr",
        "jpeg.pet" | "jpg.pet" | "jpg.fishing" | "jpg.fish" | "jpg.church" => "goonbox.cr",
        d if d.starts_with("jpg") => "goonbox.cr",
        d if d.starts_with("cyberdrop.") => "cyberdrop.cr",
        "pixhost.to" | "pixho.st" | "workingproxy.link" => "pixhost.cc",
        "turboimagehost.net" | "turboimg.net" => "turboimagehost.com",
        _ => domain,
    }
}

pub(super) fn allowed(host: &str) -> bool {
    ALL_DOMAINS.iter().any(|d| on_domain(host, d))
}

pub(super) fn query(url: &Url, key: &str) -> Option<String> {
    url.query_pairs()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
}

fn valid(host: &str, u: &Url) -> bool {
    let p = u.path().trim_end_matches('/');
    match host {
        "imgur.com" => {
            rx!(r"^/(?:a/|gallery/(?:[a-z0-9-]+-)?|t/[^/]+/)[a-z0-9]{5,7}(?:/all)?$").is_match(p)
                || rx!(r"^/(?:[a-z0-9]{5}(?:[a-z0-9]{2})?|r/[^/]+(?:/[a-z0-9]{5,7})?)$").is_match(p)
        }
        "cyberdrop.cr" => rx!(r"^/(?:(?:a|e|f)/[a-z0-9]+|[^/]+)$").is_match(p),
        "erome.com" => rx!(r"^/(?:a/[a-z0-9]+|[a-z0-9_-]+)$").is_match(p),
        "turbo.cr" => rx!(r"^/a/[a-z0-9_-]{5,}$").is_match(p),
        "goonbox.cr" | "putmega.com" => rx!(r"^/(?:album|a)/[a-z0-9_.-]+$").is_match(p),
        "imagebam.com" => rx!(r"^/(?:image|view|gallery)/[a-z0-9]+$").is_match(p),
        "imgbox.com" => rx!(r"^/(?:g/)?[a-z0-9]+$").is_match(p),
        "pixhost.cc" => rx!(r"^/gallery/[a-z0-9]+$").is_match(p),
        "imagetwist.com" => {
            rx!(r"^/p/[a-z0-9_]+/\d+(?:/[^/]+)?$").is_match(p)
                || (p.is_empty() && query(u, "fld_id").is_some() && query(u, "usr_login").is_some())
        }
        "imx.to" => rx!(r"^/g/[a-z0-9]+$").is_match(p),
        "turboimagehost.com" => rx!(r"^/(?:p/\d+/[^/]+\.html|album/\d+/[^/]+)$").is_match(p),
        "pimpandhost.com" => rx!(r"^/album/\d+$").is_match(p),
        "up2img.com" => rx!(r"^/album/[a-z0-9]{6,}/[a-z0-9_-]+$").is_match(p),
        "photobucket.com" => rx!(r"^/(?:u/[^/]+(?:/a/[a-f0-9-]+)?|user/[^/]+)$").is_match(p),
        "imgdrive.net" | "imgadult.com" | "imgwallet.com" | "imgtaxi.com" | "acidimg.cc" => {
            rx!(r"^/(gallery|user)-\d+\.html$").is_match(p)
        }
        "erocurves.com" => !p.is_empty(),
        "xxxporn.pics" => rx!(r"^/sex/[^0-9].*$").is_match(p),
        "fapcat.com" => rx!(r"^/albums/\d+/.+$").is_match(p),
        "babesource.com" => rx!(r"^/(?:galleries/[^/]+-\d+\.html|pornstars/.+)$").is_match(p),
        "pichunter.com" => rx!(r"^/(?:gallery|models)/.+$").is_match(p),
        "sexygirlspics.com" | "nastypornpics.com" | "viewgals.com" => {
            p.starts_with("/pics/")
                || (p.is_empty()
                    && u.query()
                        .is_some_and(|q| rx!(r"^q=[^&]+&log-model=1$").is_match(q)))
        }
        "commons.wikimedia.org" => {
            rx!(r"^/wiki/Category:Pictures_by_User:[a-z0-9_-]+$").is_match(p)
        }
        "wallpaperscraft.com" => {
            rx!(r"^/(?:download/[^/]+_\d+/\d+x\d+|wallpaper/[^/]+_\d+)$").is_match(p)
        }
        "pixabay.com" => rx!(r"^/(?:videos|music|sound-effects)/[a-z0-9-]+-\d+$").is_match(p),
        _ => false,
    }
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
    let hostname = u.host_str()?;
    let d = ALL_DOMAINS
        .iter()
        .copied()
        .find(|d| on_domain(hostname, d))?;
    let prefix = hostname.strip_suffix(d)?;
    let host = primary(d);
    let path = u.path();
    let ok = match (d, prefix) {
        ("imgur.com", "i.") => {
            rx!(r"^/[a-z0-9]{5}(?:[a-z0-9]{2})?(?:\.[a-z0-9]{3,5})?$").is_match(path)
        }
        ("imagebam.com", s) if rx!(r"^thumbs\d+\.$").is_match(s) => {
            rx!(r"^/\d+/[a-z0-9]+/[a-z0-9]+/[a-z0-9]+(?:_t)?\.[a-z]{3,5}$").is_match(path)
        }
        ("turboimg.net", s) if rx!(r"^[a-z0-9-]+\.$").is_match(s) && path.starts_with("/t1/") => {
            rx!(r"^/t1/\d+_[^/]+\.(?:jpe?g|png|gif)$").is_match(path)
        }
        (_, s) if host == "cyberdrop.cr" && rx!(r"^fs-\d+\.$").is_match(s) => {
            rx!(r"\.(?:[a-z0-9]{3}|jpeg|webp|tiff|ts)$").is_match(path)
        }
        ("photobucket.com", _) => matches!(prefix, "" | "app." | "next.") && valid(host, u),
        ("commons.wikimedia.org", _) => prefix.is_empty() && valid(host, u),
        ("imgur.com", "m.") | (_, "" | "www.") => valid(host, u),
        _ => false,
    };
    ok.then_some(host)
}

#[must_use]
pub fn is_container(url: &Url) -> bool {
    site_host(url).is_some()
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    let host = site_host(url)?;
    let mut u = url.clone();
    u.set_scheme("https").ok()?;
    u.set_fragment(None);
    let p = url.path().trim_end_matches('/');
    let leaf = p.rsplit('/').next()?;
    match host {
        "goonbox.cr" | "putmega.com" => u.set_path(&format!("/a/{}", leaf.rsplit('.').next()?)),
        "imgur.com" if url.host_str() == Some("i.imgur.com") => {
            u.set_path(&format!("/{}", leaf.split('.').next()?));
        }
        "imgur.com" => u.set_path(p.trim_end_matches("/all")),
        "imagebam.com" if url.host_str()?.starts_with("thumbs") => {
            let id = leaf.split('.').next()?;
            let (kind, id) = id.strip_suffix("_t").map_or(("image", id), |s| ("view", s));
            u.set_path(&format!("/{kind}/{id}"));
        }
        "turboimagehost.com" if p.starts_with("/t1/") => {
            let (id, name) = leaf.split_once('_')?;
            u.set_path(&format!("/p/{id}/{name}.html"));
        }
        "cyberdrop.cr" if url.host_str()?.starts_with("fs-") => return Some(u),
        _ => (),
    }
    u.set_host(Some(host)).ok()?;
    if !matches!(
        host,
        "imagetwist.com"
            | "erome.com"
            | "imgdrive.net"
            | "imgadult.com"
            | "imgwallet.com"
            | "imgtaxi.com"
            | "acidimg.cc"
            | "sexygirlspics.com"
            | "nastypornpics.com"
            | "viewgals.com"
    ) {
        u.set_query(None);
    }
    Some(u)
}

#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    let u = canonical(url)?;
    Some(format!(
        "{}://{}",
        u.host_str()?,
        u[url::Position::BeforePath..].trim_start_matches('/')
    ))
}
