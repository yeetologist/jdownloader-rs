use super::{Url, public, rx};

macro_rules! sites {
    ($($key:literal => [$($host:literal),+] $pattern:literal),+ $(,)?) => {
        pub const ALL_DOMAINS:&[&str]=&[$($($host,)+)+];
        fn named(h:&str,p:&str)->Option<&'static str>{
            match h {
                $($($host)|+ if rx!($pattern).is_match(p)=>Some($key),)+
                _=>None
            }
        }
    }
}
sites! {
"warez-world.org"=>["warez-world.org"] r"^/(?:download/[^/]+|link/\d+/\d+)$",
"ddl-mdh.org"=>["ddl-mdh.org","mdh.to"] r"^/(?:(?:download|video)/[^/]+|link/\d+/\d+)$",
"googlegroups.com"=>["groups.google.com","googlegroups.com"] r"^/group/[^/]+/files/?$",
"girlsreleased.com"=>["girlsreleased.com"] r"(?i)[/#](?:set/\d+|sites?/[\w.-]+|models?/\d+(?:/[^/]+)?)$",
"girlswithmuscle.com"=>["girlswithmuscle.com"] r"^/\d+/?$",
"goldesel.bz"=>["goldesel.bz","goldesel.sx","goldesel.to","saugen.to","laden.to","blockbuster.to"] r"^/[a-z0-9]+(?:/[a-z0-9-]+)?/\d+-.{4,}$",
"gloria.tv"=>["gloria.tv"] r"^/(?:media|video|post|share)/[A-Za-z0-9]+$",
"gopro.com"=>["gopro.com","plus.gopro.com"] r"^/(?:media-library/(?:[a-zA-Z0-9]+)?|v/[A-Za-z0-9]+(?:/[A-Za-z0-9]*)?)$",
"draplay.info"=>["draplay.info","asianbxkiun.pro","gogoplay4.com","gogoplay5.com","gogoplay1.com","goload.pro","asianwatch.net","dembed1.com","membed.net","membed1.net","asianplay.net","asianplay.pro","gogohd.net","anihdplay.com","goone.pro","embtaku.pro","s3taku.com","asianload.net","asianembed.io","k-vid.net","asianhdplay.net","asianhdplay.pro","asianhd1.com"] r"^/(?:(?:download|embedplus|(?:play|streaming)\.php)\?id=[^/]+|videos/[\w-]+)$",
"gronkh.tv"=>["gronkh.tv"] r"^/(?:watch/stream|streams)/\d+$",
"gta5-mods.com"=>["gta5-mods.com","www.gta5-mods.com","id.gta5-mods.com","ms.gta5-mods.com","bg.gta5-mods.com","ca.gta5-mods.com","cs.gta5-mods.com","da.gta5-mods.com","de.gta5-mods.com","el.gta5-mods.com","es.gta5-mods.com","fr.gta5-mods.com","gl.gta5-mods.com","ko.gta5-mods.com","hi.gta5-mods.com","it.gta5-mods.com","hu.gta5-mods.com","mk.gta5-mods.com","nl.gta5-mods.com","no.gta5-mods.com","pl.gta5-mods.com","pt.gta5-mods.com","ro.gta5-mods.com","ru.gta5-mods.com","sl.gta5-mods.com","fi.gta5-mods.com","sv.gta5-mods.com","vi.gta5-mods.com","tr.gta5-mods.com","uk.gta5-mods.com","zh.gta5-mods.com"] r"^/(?:tools|vehicles|paintjobs|weapons|scripts|player|maps|misc)/[a-zA-Z0-9-]{4,}(?:/download/\d+)?$",
"hamburg1.de"=>["hamburg1.de"] r"^/.+/\d+/.+\.html$",
"hdporn92.com"=>["hdporn92.com"] r"^/[A-Za-z0-9-]+/?$",
"hide.cx"=>["hide.cx"] r"^/(?:container|state)/[a-f0-9-]{32,36}$",
"hidrive.com"=>["hidrive.com","my.hidrive.com","hidrive.strato.com"] r"^/share/.+",
"hif.to"=>["hif.to","hil.to","hitf.to","hitf.cc","htfl.net","trbbt.net","turb.pw","tbit.to"] r"^/[^/]+(?:/.+)?$",
"hi-living.de"=>["hi-living.de"] r"^/.+",
"hightail.com"=>["yousendit.com","hightail.com"] r"^/download/[A-Za-z0-9_-]+$",
"hightail.com"=>["spaces.hightail.com"] r"^/(?:space|receive)/[A-Za-z0-9]+$",
"highporn.net"=>["highporn.net","tanix.net","japanhub.net","thatav.net"] r"^/video/\d+(?:/[a-z0-9-]+)?$",
"javhub.net"=>["javhub.net"] r"^/play/[A-Za-z0-9_-]+(?:/[a-z0-9-]+)?$",
"hitbdsm.com"=>["hitbdsm.com"] r"^/[\w-]+/?$",
"homemade-voyeur.com"=>["homemade-voyeur.com","yourvoyeurvideos.com"] r"^/(?:(?:tube/)?video/|tube/gallery/|\d+/)[^/]+\.html$",
"kaltura.com"=>["kaltura.com"] r"^/html5/html5lib/v\d+\.\d{1,2}/mwEmbedFrame\.php/p/\d+/uiconf_id/\d+/entry_id/[a-z0-9_]+.+",
}

fn inner(u: &Url) -> Option<Url> {
    let u = if u.scheme() == "m3u8" {
        let scheme = u.host_str()?;
        if !matches!(scheme, "https" | "http")
            || !u.path().starts_with("//")
            || !u.username().is_empty()
            || u.password().is_some()
            || u.port().is_some()
        {
            return None;
        }
        Url::parse(&format!("{scheme}:{}", &u[url::Position::BeforePath..])).ok()?
    } else {
        u.clone()
    };
    (matches!(u.scheme(), "https" | "http")
        && u.username().is_empty()
        && u.password().is_none()
        && u.port().is_none()
        && public(u.host_str()?))
    .then_some(u)
}
#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    let u = inner(url)?;
    let host = u.host_str()?;
    let h = host.strip_prefix("www.").unwrap_or(host);
    let p = u.path();
    if url.scheme() == "m3u8" || rx!(r"(?i)\.m3u8(?:%3f.*)?$").is_match(p) {
        return Some("m3u8");
    }
    if rx!(r"\.f4m$").is_match(p) {
        return Some("f4m");
    }
    if rx!(r"\.nzb(?:&.*)?$").is_match(p) {
        return Some("nzb");
    }
    if rx!(r"\.ram$").is_match(p) {
        return Some("ram");
    }
    if p.starts_with("/html5/html5lib/") {
        return named("kaltura.com", &u[url::Position::BeforePath..]);
    }
    if h == "kaltura.com"
        || h == "googlegroups.com"
        || h == "hidrive.com"
        || p.starts_with("/history/") && named(h, p) == Some("goldesel.bz")
    {
        return None;
    }
    if h == "groups.google.com" && u.scheme() != "http"
        || h == "my.hidrive.com" && u.fragment().is_some_and(|s| s.starts_with("file_id="))
    {
        return None;
    }
    if host.starts_with("www.") && h.matches('.').count() > 1 && h != "hidrive.strato.com" {
        return None;
    }
    if h == "gopro.com" && host != h && p.starts_with("/media-library/")
        || h == "plus.gopro.com" && p.starts_with("/v/")
    {
        return None;
    }
    let path = if h == "girlsreleased.com" {
        &u[url::Position::BeforePath..]
    } else if u.query().is_some()
        && !p.starts_with("/videos/")
        && named(h, &u[url::Position::BeforePath..url::Position::AfterQuery])
            == Some("draplay.info")
    {
        &u[url::Position::BeforePath..url::Position::AfterQuery]
    } else {
        p
    };
    named(h, path)
}
#[must_use]
pub fn is_container(url: &Url) -> bool {
    site_host(url).is_some()
}
#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    let site = site_host(url)?;
    let mut u = inner(url)?;
    if !matches!(site, "girlsreleased.com" | "hidrive.com" | "m3u8" | "f4m") {
        u.set_fragment(None);
    }
    match site {
        "hif.to" | "homemade-voyeur.com" => u.set_scheme("https").ok()?,
        "goldesel.bz" if !u.host_str()?.ends_with("goldesel.to") => u.set_host(Some(site)).ok()?,
        "girlswithmuscle.com" if !u.path().ends_with('/') => u.set_path(&format!("{}/", u.path())),
        "highporn.net" | "javhub.net" => {
            let h = u.host_str()?.trim_start_matches("www.").to_owned();
            u.set_host(Some(&h)).ok()?;
        }
        "draplay.info"
            if matches!(
                u.host_str()?.trim_start_matches("www."),
                "membed.net" | "membed1.net" | "dembed1.com"
            ) =>
        {
            u.set_host(Some(site)).ok()?;
        }
        _ => {}
    }
    Some(u)
}
#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    Some(canonical(url)?.to_string())
}
