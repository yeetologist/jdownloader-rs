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
    "hooktube.com" => r"watch\?v=[a-z0-9_-]+",
    "cinemaphile.com" => r"watch\?v=[a-z0-9_-]+",
    "hornoxe.com" => r"[a-z0-9-]+/",
    "hotfil.es" => r"\d+",
    "hotfiles.eu" => r"download/[^/]+/\d+",
    "hotpornfile.org" => r"[^/]+/\d+",
    "hqmaturetube.com" => r"(?:cms/watch/\d+\.php|go\?vx=[a-z0-9_/+=%-]+)",
    "huaban.com" => r"boards/\d+",
    "hypem.com" => r"(?:(?:track|item)/[a-z0-9]+|go/[a-z0-9]+/[a-z0-9]+)",
    "icerbox.com" => r"folder/[a-z0-9]{8}",
    "icloud.com" => r"sharedalbum/(?:[a-z-]+/)?#[a-z0-9_-]+",
    "ign.com" => r"(?:dor/objects/\d+/[a-z0-9_-]+/videos/.*?\d+\.html|[a-z0-9-]+/\d+/video/[a-z0-9-]+|videos/(?:\d{4}/\d{2}/\d{2}/)?[a-z0-9-]+)",
    "imagefap.com" => r"(?:gallery\.php\?p?gid=.+|gallery/.+|pictures/\d+/.*|photo/\d+.*|organizer/\d+.*|(?:usergallery|showfavorites)\.php\?userid=\d+(?:&folderid=-?\d+)?)",
    "imagecurl.com" => r"viewer\.php\?file=[a-z0-9_-]+\.[a-z]{2,4}",
    "girlswithmuscle.com" => r"\d+/?",
    "imagenetz.de" => r"(?:(?:filesgroup|download)/[a-f0-9]{32}\.html|vor-download\.php\?shortkey=[a-z0-9]+|[a-z0-9]+)",
    "imageshack.com" => r"(?:user|a)/[a-z0-9_-]+",
    "imageshack.us" => r"(?:user|a)/[a-z0-9_-]+",
    "imaglr.com" => r"post/\d+",
    "player.imcontent.me" => r"v/[a-z0-9]+",
    "in91vip.win" => r"(?:go/)?[a-z0-9]+",
    "lnk2.cc" => r"(?:go/)?[a-z0-9]+",
    "infidrive.net" => r"file/\d+",
    "invidious.snopyta.org" => r"watch\?v=[a-z0-9_-]+",
    "invidious.kavin.rocks" => r"watch\?v=[a-z0-9_-]+",
    "invidious.zapashcanon.fr" => r"watch\?v=[a-z0-9_-]+",
    "invidious.fdn.fr" => r"watch\?v=[a-z0-9_-]+",
    "yewtu.be" => r"watch\?v=[a-z0-9_-]+",
    "invidious.tube" => r"watch\?v=[a-z0-9_-]+",
    "invidious.xyz" => r"watch\?v=[a-z0-9_-]+",
    "invidiou.site" => r"watch\?v=[a-z0-9_-]+",
    "invidious.site" => r"watch\?v=[a-z0-9_-]+",
    "invidious.mservice.ru.com" => r"watch\?v=[a-z0-9_-]+",
    "tube.connect.cafe" => r"watch\?v=[a-z0-9_-]+",
    "vid.mint.lgbt" => r"watch\?v=[a-z0-9_-]+",
    "is.gd" => r"[a-z0-9]+",
    "iwara.tv" => r"(?:(?:users|profile)/[^/?]+(?:/videos)?|videos?/[a-z0-9]+|playlist/[a-f0-9-]+)",
    "trollvids.com" => r"(?:(?:users|profile)/[^/?]+(?:/videos)?|videos?/[a-z0-9]+|playlist/[a-f0-9-]+)",
    "iwara.ai" => r"(?:(?:users|profile)/[^/?]+(?:/videos)?|videos?/[a-z0-9]+|playlist/[a-f0-9-]+)",
    "javcl.com" => r"[a-z0-9-]+",
    "javfree.sh" => r"\d+/[a-z0-9_-]+\.html",
    "javhd.com" => r"[a-z]{2}/(?:id/\d+(?:/[a-z0-9-]+)?|studio/room/[^/]+/video/[a-z0-9_-]+)",
    "javhd.today" => r"\d+/[a-z0-9_-]+/",
    "javhdz.today" => r"\d+/[a-z0-9_-]+/",
    "jianguoyun.com" => r"p/[a-z0-9_-]+(?:#dir=[^<>:/]+)?",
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
    let host = u.host_str()?;
    let site = ALL_DOMAINS.iter().copied().find(|d| on_domain(host, d))?;
    let path = &u[url::Position::BeforePath..];
    if !accepts(site, path) {
        return None;
    }
    let prefix = host.strip_suffix(site)?;
    let prefix = prefix.strip_suffix('.').unwrap_or(prefix);
    let normal = matches!(prefix, "" | "www");
    let excluded = rx!(
        r"^/(?:category|(?:picdumps|sonstiges|eigener-content|comics-cartoons|amazon|witze|fun-clips|fun-bilder|sexy|kurzfilme|bastelstunde|games|fun-links|natur-technik|feed|shop|images|page)/)"
    );
    let valid = match site {
        "ign.com" if rx!(r"^/videos/\d{4}/").is_match(path) => normal,
        "ign.com" => rx!(r"^[a-z0-9]+$").is_match(prefix),
        "iwara.tv" | "iwara.ai" | "trollvids.com" => rx!(r"^[a-z0-9]*$").is_match(prefix),
        "imagecurl.com" => normal && u.scheme() == "http",
        "player.imcontent.me" => prefix.is_empty(),
        "hornoxe.com" => normal && !excluded.is_match(path),
        "hotpornfile.org" => normal && !rx!(r"^/page").is_match(path),
        "imagefap.com" => normal && !rx!(r"^/gallery/search=").is_match(path),
        "hooktube.com" | "cinemaphile.com" => normal,
        _ if rx!(r"^/watch\?").is_match(path) => rx!(r"^[a-z0-9.-]*$").is_match(prefix),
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
    let mut out = u.clone();
    if site != "imagecurl.com" {
        out.set_scheme("https").ok()?;
    }
    if site == "imageshack.us" {
        out.set_host(Some("imageshack.com")).ok()?;
    }
    if !matches!(site, "icloud.com" | "jianguoyun.com") {
        out.set_fragment(None);
    }
    Some(out)
}

#[must_use]
pub fn link_id(u: &Url) -> Option<String> {
    canonical(u).map(Into::into)
}
