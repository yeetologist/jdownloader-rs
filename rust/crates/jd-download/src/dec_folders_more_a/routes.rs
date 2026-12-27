use super::{Url, on_domain, rx};

macro_rules! sites {
    ($($site:literal $(| $alias:literal)*),+ $(,)?) => {
        pub const ALL_DOMAINS: &[&str] = &[$($site, $($alias,)*)+];
        fn primary(domain: &str) -> Option<&'static str> {
            match domain {
                $($site $(| $alias)* => Some($site),)+
                _ => None
            }
        }
        pub(super) fn scope(site: &str) -> fn(&str) -> bool {
            match site {
                "transfert.free.fr" => |h| h == "api.scw.iliad.fr",
                "fromsmash.com" => |h| h.ends_with(".fromsmash.co"),
                "idrive.com" => |h| on_domain(h, "idrive.com"),
                _ => match site {
                    $($site => |h| family(h) == Some($site),)+
                    _ => |_| false
                }
            }
        }
    };
}
sites! {
    "cloud.saikoanimes.net",
    "download.saikoanimes.net",
    "storage.saikoanimes.net",
    "easyupload.io",
    "emload.com" | "emload.al" | "wdupload.com",
    "fshare.vn",
    "file-upload.net",
    "fileconvoy.com",
    "filefactory.com",
    "filer.net",
    "files.fm",
    "filesmonster.com",
    "filesfly.cc",
    "fireload.com",
    "4share.vn",
    "4shared.com" | "4shared-china.com" | "4s.io",
    "transfert.free.fr",
    "fromsmash.com",
    "gigapeta.com",
    "high-way.me",
    "hulkshare.com" | "hu.lk",
    "idrive.com",
    "jumploads.com" | "goloady.com",
    "koofr.net" | "k00.fr" | "koofr.eu",
    "kshared.com",
    "livedrive.com",
    "luscious.net",
    "meocloud.pt",
}
pub(super) fn family(host: &str) -> Option<&'static str> {
    if let Some(site) = primary(host) {
        return Some(site);
    }
    if matches!(host, "up.4share.vn" | "www.up.4share.vn") {
        return Some("4share.vn");
    }
    let (sub, domain) = host.split_once('.')?;
    let site = primary(domain)?;
    let valid = match site {
        "transfert.free.fr" | "cloud.saikoanimes.net" => false,
        "high-way.me" => matches!(sub, "www" | "cloud"),
        "files.fm" | "koofr.net" => rx!(r"^[a-z0-9_]+$").is_match(sub),
        "livedrive.com" => rx!(r"^[a-z0-9-]+$").is_match(sub),
        "fromsmash.com" => rx!(r"^[a-z0-9_-]+$").is_match(sub),
        "luscious.net" => matches!(sub, "www" | "members"),
        _ => sub == "www",
    };
    valid.then_some(site)
}
fn matches_path(u: &Url, site: &str) -> bool {
    let path = u.path();
    let pattern = match site {
        "cloud.saikoanimes.net" => rx!(r"^/share/[a-z0-9]+/files/[a-f0-9-]+$"),
        "download.saikoanimes.net" | "storage.saikoanimes.net" => rx!(r"^/drive/s/[a-z0-9:]+$"),
        "easyupload.io" | "livedrive.com" => rx!(r"^/.+$"),
        "emload.com" => rx!(r"^/(?:v2/)?folder/.+$"),
        "fshare.vn" | "filer.net" => rx!(r"^/folder/[a-z0-9]+$"),
        "file-upload.net" => rx!(r"^/gal-\d+/[a-z0-9]+/\d+\.html$"),
        "fileconvoy.com" => {
            return path == "/dfl.php"
                && u.query()
                    .is_some_and(|q| rx!(r"^id=[a-z0-9]+$").is_match(q));
        }
        "filefactory.com" => rx!(r"^/(?:share/fi:[a-z0-9,:]+|folder/[a-f0-9]{16})$"),
        "files.fm" => rx!(r"^/u/[a-z0-9]+$"),
        "filesmonster.com" => {
            return path == "/folders.php"
                && u.query()
                    .is_some_and(|q| rx!(r"^fid=(?:[a-z0-9_-]{22,}|\d+)$").is_match(q));
        }
        "filesfly.cc" => rx!(r"^/folders/[a-z0-9-]{10,}$"),
        "fireload.com" => rx!(r"^/folder/[a-z0-9]{32,}/[^/]*$"),
        "4share.vn" => rx!(r"^/(?:d|dlist)/[a-f0-9]{16}$"),
        "4shared.com" => rx!(r"^/(?:dir|folder|minifolder)/[a-z0-9_-]+(?:/(?:\d+/)?[a-z0-9_-]*)?$"),
        "transfert.free.fr" => rx!(r"^/[a-z0-9]{2,}$"),
        "fromsmash.com" => rx!(r"^/[^/]+$"),
        "gigapeta.com" => rx!(r"^/folder/[a-f0-9]{10,}$"),
        "high-way.me" if u.host_str() == Some("cloud.high-way.me") => rx!(r"^/cloud(?:/.+)?$"),
        "high-way.me" if path == "/download.php" => {
            return matches!(u.fragment(), Some("torrent" | "usenet"));
        }
        "high-way.me" => rx!(r"^/pages/(?:center|torrent|usenet)/?$"),
        "hulkshare.com" => rx!(r#"^/[a-z0-9_-]+(?:/[^<>"/]+)?$"#),
        "idrive.com" if path == "/idrive/sh/sh" => {
            return u
                .query()
                .is_some_and(|q| rx!(r"^k=[a-z0-9]{2,}$").is_match(q));
        }
        "idrive.com" => rx!(r"^/idrive/sh/sh/[a-z0-9]{2,}(?:/.+)?$"),
        "jumploads.com" | "kshared.com" => rx!(r"^/folder/[a-z0-9]+(?:/[^/]+)?$"),
        "koofr.net" => rx!(r"^/(?:links/[a-f0-9-]+.+|[a-z0-9]+)$"),
        "luscious.net" => rx!(r"^/albums/[a-z0-9_-]+_\d+/?$"),
        "meocloud.pt" => rx!(r"^/link/[a-f0-9-]+/.{2,}$"),
        _ => return false,
    };
    pattern.is_match(path)
}
#[must_use]
pub fn site_host(u: &Url) -> Option<&'static str> {
    if !matches!(u.scheme(), "http" | "https")
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
        || u.fragment()
            .is_some_and(|f| f.starts_with("jd-file=") || f.starts_with("fileid="))
    {
        return None;
    }
    let site = family(u.host_str()?)?;
    matches_path(u, site).then_some(site)
}
#[must_use]
pub fn is_container(u: &Url) -> bool {
    site_host(u).is_some()
}
#[must_use]
pub fn canonical(u: &Url) -> Option<Url> {
    let site = site_host(u)?;
    let mut out = u.clone();
    out.set_scheme("https").ok()?;
    if site != "high-way.me" || u.path() != "/download.php" {
        out.set_fragment(None);
    }
    if matches!(site, "4share.vn" | "jumploads.com" | "hulkshare.com") {
        out.set_host(Some(site)).ok()?;
    }
    if site == "4shared.com" {
        let p = rx!(r"^/([^/]+/[^/]+)/\d+/(.+)$").replace_all(u.path(), "/$1/$2");
        out.set_path(&p);
    }
    Some(out)
}
#[must_use]
pub fn link_id(u: &Url) -> Option<String> {
    let mut out = canonical(u)?;
    if !matches!(
        site_host(u)?,
        "koofr.net" | "fileconvoy.com" | "filesmonster.com" | "idrive.com"
    ) {
        out.set_query(None);
    }
    Some(out.into())
}
