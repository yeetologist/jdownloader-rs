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
    "snurl.com" => r"\w+",
    "snipurl.com" => r"\w+",
    "sn.im" => r"\w+",
    "snipr.com" => r"\w+",
    "solarmovie.cx" => r"movie/[\w-]+-\d+",
    "solarmovie.cr" => r"movie/[\w-]+-\d+",
    "solarmovie.one" => r"movie/[\w-]+-\d+",
    "soundsnap.com" => r"node/\d+",
    "soundclick.com" => r".*bandID=\d+.*",
    "spiegel.de" => r".+",
    "spon.de" => r"[a-z0-9]+",
    "isrbx.me" => r"(?:[0-9]+-.*?\.html|go/[a-f0-9]{100,})",
    "isbox.net" => r"(?:[0-9]+-.*?\.html|go/[a-f0-9]{100,})",
    "biq.to" => r"go/[a-f0-9]{100,}",
    "sta.sh" => r"(?:zip/)?[a-z0-9]+",
    "stahomat.cz" => r#"detail/[^<>"]*"#,
    "stahomat.sk" => r#"detail/[^<>"]*"#,
    "stayonline.pro" => r"l/[a-z0-9]+",
    "storjshare.io" => r"s/[a-z0-9]{28}/.+",
    "stream-mdh.co" => r"(?:view|video)/.*?/.+",
    "streamrecorder.io" => r"(?:userrecordings(?:/(?:recording|playlist)/\d+)?|clip/[^/?#]+)",
    "subsource.net" => r"subtitles/[\w-]+",
    "suicidegirls.com" => r"(?:girls|members)/[\w-]+/(?:album/\d+/[\w-]+/)?",
    "sweetporn.org" => r"[a-z0-9-]+(?:/.*)?",
    "sitesrip.org" => r"[a-z0-9-]+(?:/.*)?",
    "pornrips.org" => r"[a-z0-9-]+(?:/.*)?",
    "hdpornclub.biz" => r"[a-z0-9-]+(?:/.*)?",
    "swrmediathek.de" => r"player\.htm\?show=[a-f0-9-]+",
    "sexuria.net" => r"\d+-[a-z0-9-]+\.html",
    "sexuria.org" => r"\d+-[a-z0-9-]+\.html",
    "sexuria.com" => r"(?:(?:v1/)?(?:Pornos_Kostenlos_.*?_\d+|dl_links_\d+_\d+)\.html|out\.php\?id=\d+&part=\d+&link=\d+)",
    "sexuria.to" => r"(?:(?:v1/)?(?:Pornos_Kostenlos_.*?_\d+|dl_links_\d+_\d+)\.html|out\.php\?id=\d+&part=\d+&link=\d+)",
    "sxyprn.com" => r".+",
    "sxyprn.net" => r".+",
    "szort.pl" => r".{3,}",
    "taiwebs.com" => r".+\d+\.html",
    "br0wsers.com" => r"blog/detail/[\w-]+-\d+-\d+\.html",
    "ted.com" => r"(?:talks/(?:lang/[a-z-]+/)?\w+|\w+\?language=\w+|playlists/\d+/[^/]+)",
    "terabytez.org" => r"[a-f0-9]{16}(?:/[^/]+)?",
}

pub(super) fn sr_host(h: &str) -> bool {
    rx!(r"^(?:\w+\.)*(?:isra?bo?x(?:-music)?\.[a-z]+|isbox\.net|isrbx\.me)$").is_match(h)
}
pub(super) fn domain(h: &str) -> Option<&'static str> {
    ALL_DOMAINS
        .iter()
        .copied()
        .find(|d| on_domain(h, d))
        .or_else(|| sr_host(h).then_some("isrbx.me"))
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
    let h = u.host_str()?;
    let site = domain(h)?;
    let path = &u[url::Position::BeforePath..];
    if !accepts(site, path) {
        return None;
    }
    let normal = h == site || h.strip_prefix("www.") == Some(site);
    let valid = match site {
        "snurl.com" | "snipurl.com" | "sn.im" | "snipr.com" => rx!(r"^[\w.]+$").is_match(h),
        "isrbx.me" | "isbox.net" => {
            sr_host(h)
                && (!rx!(r"^/go/").is_match(path)
                    || h.strip_prefix("www.").unwrap_or(h).split('.').count() == 2)
        }
        "solarmovie.cx" | "solarmovie.cr" | "solarmovie.one" | "taiwebs.com" => {
            normal
                || h.strip_suffix(site)
                    .is_some_and(|p| rx!(r"^\w+\.$").is_match(p))
        }
        "storjshare.io" => h == "link.storjshare.io",
        "stahomat.cz" | "stahomat.sk" => normal && u.scheme() == "http",
        "sweetporn.org" | "sitesrip.org" | "pornrips.org" | "hdpornclub.biz" => {
            normal && !rx!(r"^/(category|tag|wp-content)").is_match(path)
        }
        "szort.pl" => normal && !rx!(r"^/style\.css").is_match(path),
        _ => normal,
    };
    valid.then_some(site)
}
#[must_use]
pub fn is_container(u: &Url) -> bool {
    site_host(u).is_some()
}
#[must_use]
pub fn canonical(u: &Url) -> Option<Url> {
    let site = site_host(u)?;
    let mut v = u.clone();
    if !matches!(site, "stahomat.cz" | "stahomat.sk") {
        v.set_scheme("https").ok()?;
    }
    if site == "sexuria.to" {
        v.set_host(Some(if u.host_str() == Some(site) {
            "sexuria.com"
        } else {
            "www.sexuria.com"
        }))
        .ok()?;
    }
    if site == "storjshare.io" {
        v.set_query(None);
    }
    v.set_fragment(None);
    is_container(&v).then_some(v)
}
#[must_use]
pub fn link_id(u: &Url) -> Option<String> {
    canonical(u).map(Into::into)
}
