use super::{Url, rx};
const FEMBED: &[&str] = &[
    "fembed.com",
    "fembed.net",
    "there.to",
    "gcloud.live",
    "plycdn.xyz",
    "hlsmp4.com",
    "svpri.xyz",
    "asianclub.nl",
    "asianclub.tv",
    "javcl.me",
    "javjav.top",
    "feurl.com",
    "zidiplay.com",
    "embed.media",
    "javideo.pw",
    "playvideo.best",
    "ffem.club",
    "dunbed.xyz",
    "embed.casa",
    "sexhd.co",
    "fileone.tv",
    "luxubu.review",
    "anime789.com",
    "femax20.com",
    "smartshare.tv",
    "cercafilm.net",
    "watchjavnow.xyz",
    "layarkacaxxi.icu",
    "mycloudzz.com",
    "purefiles.in",
    "rapidplay.org",
    "2tazhfx9vrx4jnvaxt87sknw5eqbd6as.club",
    "av-th.info",
    "embedsito.com",
    "vanfem.com",
];
const WATCH: &[&str] = &[
    "watch-jav-english.live",
    "dutrag.com",
    "nekolink.site",
    "pornhole.club",
    "javip.pro",
    "javlove.club",
    "javguru.tk",
    "diasfem.com",
    "cloudrls.com",
    "embedaio.com",
    "fakyutube.com",
    "javhdfree.icu",
    "fembed-hd.com",
    "suzihaza.com",
    "mambast.tk",
    "javpoll.com",
    "fembed9hd.com",
    "faurl.ga",
    "i18n.pw",
    "zojav.com",
    "imfb.xyz",
    "javenglish.me",
];
const FC: &[&str] = &[
    "fc.lc",
    "fcc.lc",
    "short.fc-lc.com",
    "short.articlix.com",
    "fc-lc.com",
    "fc-lc.xyz",
];
pub const ALL_DOMAINS: &[&str] = &[
    "2tazhfx9vrx4jnvaxt87sknw5eqbd6as.club",
    "8muses.com",
    "8tracks.com",
    "anime789.com",
    "asianclub.nl",
    "asianclub.tv",
    "av-th.info",
    "cercafilm.net",
    "cloudrls.com",
    "d-ld.net",
    "diasfem.com",
    "discuss.eroscripts.com",
    "dunbed.xyz",
    "dutrag.com",
    "dw.com",
    "dwnld.net",
    "ebay.com",
    "ebiblioteca.org",
    "efukt.com",
    "elitebabes.com",
    "embed.casa",
    "embed.media",
    "embedaio.com",
    "embedsito.com",
    "embedy.cc",
    "emulatorgames.net",
    "emuparadise.me",
    "epubbooks.com",
    "erotelki.org",
    "etsy.com",
    "exposure.co",
    "fakku.net",
    "fakyutube.com",
    "fantasymassage.com",
    "faurl.ga",
    "fbjav.com",
    "fbjav.net",
    "fc-lc.com",
    "fc-lc.xyz",
    "fc.lc",
    "fcc.lc",
    "femax20.com",
    "fembed-hd.com",
    "fembed.com",
    "fembed.net",
    "fembed9hd.com",
    "festivalohnebands.de",
    "feurl.com",
    "fex.net",
    "ffem.club",
    "fileone.tv",
    "gcloud.live",
    "hlsmp4.com",
    "i18n.pw",
    "imfb.xyz",
    "javcl.me",
    "javenglish.me",
    "javguru.tk",
    "javhdfree.icu",
    "javideo.pw",
    "javip.pro",
    "javjav.top",
    "javlove.club",
    "javpoll.com",
    "layarkacaxxi.icu",
    "luxubu.review",
    "mambast.tk",
    "mycloudzz.com",
    "nekolink.site",
    "playvideo.best",
    "plycdn.xyz",
    "pornhole.club",
    "purefiles.in",
    "rapidplay.org",
    "sexhd.co",
    "short.articlix.com",
    "short.fc-lc.com",
    "smartshare.tv",
    "suzihaza.com",
    "svpri.xyz",
    "there.to",
    "vanfem.com",
    "watch-jav-english.live",
    "watchjavnow.xyz",
    "zidiplay.com",
    "zojav.com",
];
fn domain(h: &str) -> Option<&'static str> {
    let bare = h.strip_prefix("www.").unwrap_or(h);
    if bare == "dwnld.net" || bare == "d-ld.net" || rx!(r"^\w+\.(?:dwnld|d-ld)\.net$").is_match(h) {
        return Some("d-ld.net");
    }
    if rx!(r"^ebay\.[a-z]{2,3}(?:\.[a-z]{2})?$").is_match(bare) {
        return Some("ebay.com");
    }
    if h == "members.fantasymassage.com" {
        return Some("fantasymassage.com");
    }
    if h == "comics.8muses.com" {
        return Some("8muses.com");
    }
    if h != "www.exposure.co" && rx!(r"^[a-z0-9]+\.exposure\.co$").is_match(h) {
        return Some("exposure.co");
    }
    if bare == "fbjav.com" {
        return Some("fbjav.net");
    }
    if bare == "discuss.eroscripts.com" && bare != h {
        return None;
    }
    if matches!(bare, "exposure.co" | "fantasymassage.com") {
        return None;
    }
    for group in [FEMBED, WATCH, FC] {
        if group.contains(&bare) {
            return group.first().copied();
        }
    }
    ALL_DOMAINS.iter().copied().find(|d| bare == *d)
}
pub(super) fn allowed(h: &str) -> bool {
    domain(h).is_some() || h == "api.fex.net"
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
    let host = domain(u.host_str()?)?;
    let path = u.path();
    let full = &u[url::Position::BeforePath..url::Position::AfterQuery];
    matches_path(host, u, path, full).then_some(host)
}
fn matches_path(host: &str, u: &Url, path: &str, full: &str) -> bool {
    match host {
        "dw.com" => rx!(r"^/[a-z]{2}/[^/]+/(av|video)-\d+$").is_match(path),
        "d-ld.net" => rx!(r"^/[a-f0-9]+$").is_match(path),
        "ebay.com" => rx!(r"^/itm/\d+").is_match(path),
        "ebiblioteca.org" => rx!(r"^/(lecturas/\?/v/\d+|descargar\.php\?.+)$").is_match(full),
        "efukt.com" => rx!(r"^/(\d+[\w-]+\.html|(?:out|view\.gif)\.php\?id=\d+)$").is_match(full),
        "8muses.com" => rx!(r"^/(?:(?:comix/|comics/)?(?:index/category/[\w-]+|album(?:/[\w-]+){1,6})|forum/[a-z0-9-]+/\d+/[a-z0-9-]+/(?:page-\d+)?)$").is_match(path),
        "8tracks.com" => rx!(r"^/[\w-]+/[\w-]+$").is_match(path)
            && !rx!(r"^/(?:(?:assets_js|explore|auth|settings|mixes|developers|users|job|collections|sonos)/|[\w-]+/homepage$|sets/new$)").is_match(path),
        "elitebabes.com" => rx!(r"^/[a-z0-9-]+/?$").is_match(path)
            && !rx!(r"^/(?:18usc2257|advertisers|community|contribute|dmca|erotic-art-channels|faves|history|leaderboard|models|privacy-policy|tags|watch-later)/?$").is_match(path),
        "embedy.cc" => rx!(r"^/movies/[a-z0-9=]+$").is_match(path),
        "emuparadise.me" => rx!(r"^/(?:[^/]+/[^/]+/\d+|roms/roms\.php\?gid=\d+)$").is_match(full),
        "emulatorgames.net" => rx!(r"^/(roms|download)/.+").is_match(path),
        "epubbooks.com" => rx!(r"^/book/\d+-[a-z0-9-]+$").is_match(path),
        "discuss.eroscripts.com" => rx!(r"^/t/[\w/-]+$").is_match(path),
        "erotelki.org" => rx!(r#"^/(?:(?:(?:photos|videos)/)?[\w-]+/\d+-[\w+-]+\.html|engine/go\.php\?url=[^<>"']+)$"#).is_match(full),
        "etsy.com" => rx!(r"^/(?:[^/]+/)?listing/\d+/[a-z0-9-]+$").is_match(path),
        "exposure.co" => rx!(r"^/[\w-]+$").is_match(path),
        "fembed.com" | "watch-jav-english.live" => rx!(r"^/[fv]/[\w-]+$").is_match(path)
            && u.fragment().is_none_or(|s| rx!(r"^javclName=[a-f0-9]+$").is_match(s)),
        "fakku.net" => rx!(r"^/[\w-]+/[\w-]+/read$").is_match(path),
        "fantasymassage.com" => rx!(r"^/[a-z]{2}/(?:(?:video|picture)//[\w-]+/\d+|pornstar//\d+/[\w-]+)$").is_match(path),
        "fbjav.net" => rx!(r"^/\w+-\d+[^/]*$").is_match(path),
        "fc.lc" => rx!(r"^/[a-z0-9]{2,}$").is_match(path),
        "festivalohnebands.de" => rx!(r"^/bilder/(?:[\w-]+/)?$").is_match(path),
        "fex.net" => rx!(r"^/(?:[a-z]{2}/)?s/[a-z0-9]{3,}$").is_match(path)
            && u.fragment().is_none_or(|f| rx!(r"^\d+$").is_match(f)),
        _ => false,
    }
}
#[must_use]
pub fn is_container(u: &Url) -> bool {
    site_host(u).is_some()
}
#[must_use]
pub fn canonical(u: &Url) -> Option<Url> {
    let host = site_host(u)?;
    let mut out = u.clone();
    out.set_scheme("https").ok()?;
    if !matches!(host, "fex.net" | "fembed.com" | "watch-jav-english.live") {
        out.set_fragment(None);
    }
    Some(out)
}
#[must_use]
pub fn link_id(u: &Url) -> Option<String> {
    let url = canonical(u)?;
    let host = site_host(u)?;
    let start = if host == "exposure.co" {
        url::Position::BeforeHost
    } else {
        url::Position::BeforePath
    };
    Some(format!("{host}://{}", url[start..].trim_matches('/')))
}
