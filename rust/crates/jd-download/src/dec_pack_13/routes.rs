use super::{Url, on_domain, rx};

macro_rules! routes {
    ($($host:literal => $path:literal),+ $(,)?) => {
        pub const ALL_DOMAINS: &[&str] = &[$($host),+];
        fn accepts(site: &str, path: &str) -> bool {
            match site {
                $($host => rx!(concat!("^/", $path, "$")).is_match(path),)+
                _ => false,
            }
        }
    }
}
routes! {
    "urlcut.com" => r"[a-z0-9]+",
    "rapidmoviez.me" => r"release/[a-z0-9_-]+",
    "rapidmoviez.com" => r"release/[a-z0-9_-]+",
    "rapidmoviez.cr" => r"release/[a-z0-9_-]+",
    "rapidmoviez.lat" => r"release/[a-z0-9_-]+",
    "rmz.watch" => r"release/[a-z0-9_-]+",
    "rmz.cr" => r"release/[a-z0-9_-]+",
    "rapidmoviez.click" => r"release/[a-z0-9_-]+",
    "rapidmoviez.website" => r"release/[a-z0-9_-]+",
    "rapidmoviez.online" => r"release/[a-z0-9_-]+",
    "rmz.lat" => r"release/[a-z0-9_-]+",
    "rokfin.com" => r"(?:post|stream)/[0-9]+",
    "romhustler.org" => r"rom/[^/]+/[^/]+(?:/[^/]+)?",
    "romhustler.net" => r"rom/[^/]+/[^/]+(?:/[^/]+)?",
    "rozhlas.cz" => r"[a-z0-9-]+-[0-9]+",
    "hoerbuch.in" => r"(?:protection/(?:folder_\d+|[a-z0-9]+/[a-z0-9]+)\.html|wp/goto/Download/\d+)",
    "hoerbuch.us" => r"(?:protection/(?:folder_\d+|[a-z0-9]+/[a-z0-9]+)\.html|wp/goto/Download/\d+)",
    "rtl.be" => r".*/video/\d+(?:\.aspx)?",
    "rutube.ru" => r"(?:tracks/\d+\.html|(?:(?:play|video)/)?embed/[a-z0-9_]+(?:.*?p=[a-z0-9_-]+)?|video/[a-f0-9]{32})",
    "video.rutube.ru" => r"(?:[a-f0-9]{32}|\d+)",
    "rumble.com" => r"(?:[^/]+\.html|embedJS/[a-z0-9]+)",
    "safego.cc" => r"safe\.php\?url=[a-z0-9_/+=%-]+",
    "satdl.com" => r"decrypt.+",
    "save.tv" => r"STV/M/obj/archive/(?:Horizontal)?VideoArchive\.cfm.*",
    "scnlog.me" => r"(?:[a-z0-9_-]+/?){2,}",
    "scnlog.eu" => r"(?:[a-z0-9_-]+/?){2,}",
    "scnlog.life" => r"(?:[a-z0-9_-]+/?){2,}",
    "seedr.cc" => r"files(?:/\d+)?",
    "sex3.com" => r"go\?vx=[a-z0-9]+",
    "shorts.sex.com" => r"[a-z0-9_-]+/video/[a-z0-9_-]+",
    "sextb.net" => r"[a-z0-9_-]+",
    "shahid.mbc.net" => r"(?:media/video|ar/episode)/\d+(?:/[a-z0-9_]+)?",
    "bluefishtv.com" => r"Store/[a-z_]+/\d+/.*",
    "shooshtime.com" => r"videos/\d+/[a-z0-9_-]+/?",
    "shotzon.com" => r"(?:full/\?api=[a-f0-9]+&url=[a-z0-9_/+=%-]+|[a-z0-9]{2,})",
    "enagato.com" => r"(?:full/\?api=[a-f0-9]+&url=[a-z0-9_/+=%-]+|[a-z0-9]{2,})",
    "sketchfab.com" => r"(?:3d-models/[a-z0-9-]+-[a-f0-9]{32}|models/[a-f0-9]{32}/embed)",
    "wallpaper.skins.be" => r"[a-z-]+/\d+/\d{3,4}x\d{3,4}/",
    "slideslive.com" => r"\d+/[a-z0-9_-]+",
    "slushe.com" => r"galleries/[a-z0-9-]+-\d+\.html",
}

#[must_use]
pub fn site_host(u: &Url) -> Option<&'static str> {
    if !matches!(u.scheme(), "https" | "http")
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return None;
    }
    let h = u.host_str()?;
    let site = ALL_DOMAINS
        .iter()
        .copied()
        .filter(|d| on_domain(h, d))
        .max_by_key(|d| d.len())?;
    let prefix = h.strip_suffix(site)?;
    let normal = matches!(prefix, "" | "www.");
    let valid = match site {
        "urlcut.com" => rx!(r"^[a-z0-9_.]*$").is_match(prefix),
        "satdl.com" => rx!(r"^(?:[a-z0-9_]+\.)?$").is_match(prefix),
        "rozhlas.cz" => rx!(r"^(?:[a-z0-9]+\.)?$").is_match(prefix),
        "shorts.sex.com" | "video.rutube.ru" => prefix.is_empty(),
        "wallpaper.skins.be" => normal && u.scheme() == "http",
        _ => {
            normal
                || (prefix == "v2."
                    && (site.starts_with("rapidmoviez.") || site.starts_with("rmz.")))
        }
    };
    (valid
        && accepts(
            site,
            &u[url::Position::BeforePath..url::Position::AfterQuery],
        ))
    .then_some(site)
}
#[must_use]
pub fn is_container(u: &Url) -> bool {
    site_host(u).is_some()
}
#[must_use]
pub fn canonical(u: &Url) -> Option<Url> {
    let site = site_host(u)?;
    let mut out = u.clone();
    out.set_fragment(None);
    if site != "wallpaper.skins.be" {
        out.set_scheme("https").ok()?;
    }
    let host = match site {
        "scnlog.eu" | "scnlog.life" => "scnlog.me",
        "hoerbuch.in" => "hoerbuch.us",
        _ if u.host_str()?.starts_with("v2.") && u.path().starts_with("/release/") => site,
        _ => return Some(out),
    };
    out.set_host(Some(host)).ok()?;
    Some(out)
}
#[must_use]
pub fn link_id(u: &Url) -> Option<String> {
    canonical(u).map(Into::into)
}
