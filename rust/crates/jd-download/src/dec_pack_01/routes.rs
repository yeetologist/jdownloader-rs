use super::{Url, on_domain, param, rx};
macro_rules! routes {
    ($([$main:literal $(, $alias:literal)*]),*) => {
        pub const ALL_DOMAINS: &[&str] = &[$($main, $($alias,)*)*];
        fn primary(host: &str) -> Option<&'static str> {
            match host {
                $($main $(| $alias)* => Some($main),)*
                _ => None,
            }
        }
    };
}
routes!(
    ["abc.net.au"],
    ["abdl.st"],
    ["adultdb.io"],
    ["adultempire.com"],
    [
        "ak.sv",
        "akwam.to",
        "akwam.org",
        "akwam.cx",
        "akwam.cc",
        "akwam.bond",
        "akwam.cz",
        "akwam.news",
        "akwam.im"
    ],
    ["ally.sh", "al.ly", "dausel.co"],
    ["alphatv.gr"],
    ["amateurgalore.net"],
    [
        "anilinkz.com",
        "anilinkz.tv",
        "anilinkz.io",
        "anilinkz.to",
        "aniwatcher.com",
        "aniwatcher.tv",
        "aniwatcher.io",
        "aniwatcher.to"
    ],
    [
        "animefrenzy.cc",
        "animefrenzy.vip",
        "animefrenzy.net",
        "animefrenzy.org"
    ],
    ["anime-ultime.net"],
    ["app.frame.io"],
    ["archivebate.com", "archivebate.cc"],
    ["areena.yle.fi"],
    ["audionow.de", "plus.rtl.de"],
    ["av-th.co", "av-th.net"],
    ["aventertainments.com"],
    [
        "avxhome.st",
        "xsava.xyz",
        "avxhm.in",
        "zavat.pw",
        "avh.world",
        "avaxhome.ws",
        "avaxhome.bz",
        "avaxhome.cc",
        "avaxhome.in",
        "avaxhome.pro",
        "avaxho.me",
        "avaxhm.com",
        "avxhm.is",
        "avxhm.se",
        "avxhome.se",
        "avxhome.in",
        "avxde.org",
        "avxlive.icu"
    ],
    [
        "badoinkvr.com",
        "kinkvr.com",
        "babevr.com",
        "vrcosplayx.com",
        "18vr.com",
        "povr.com"
    ],
    ["bang.com", "videosz.com", "eroticavipclub.com"],
    [
        "bangbrosold.com",
        "bangbros.com",
        "bangbrothers.com",
        "bangbrothers.net",
        "mygf.com",
        "members.bangbros.com",
        "members.mygf.com"
    ],
    [
        "bato.to",
        "battwo.com",
        "batotoo.com",
        "dto.to",
        "hto.to",
        "mangatoto.to",
        "mto.to",
        "wto.to",
        "comiko.net",
        "batocomic.com",
        "batocomic.net",
        "batocomic.org",
        "comiko.org",
        "mangatoto.com",
        "mangatoto.net",
        "mangatoto.org",
        "readtoto.com",
        "readtoto.net",
        "readtoto.org",
        "xbato.com",
        "xbato.net",
        "xbato.org",
        "zbato.com",
        "zbato.net",
        "zbato.org",
        "ato.to",
        "bato.ac",
        "bato.bz",
        "bato.cc",
        "bato.cx",
        "bato.day",
        "bato.id",
        "bato.pw",
        "bato.red",
        "bato.run",
        "bato.sh",
        "bato.vc",
        "batoto.in",
        "batoto.tv",
        "batotwo.com",
        "batpub.com",
        "batread.com",
        "jto.to",
        "kuku.to",
        "lto.to",
        "nto.to",
        "okok.to",
        "ruru.to",
        "vba.to",
        "vto.to",
        "wba.to",
        "xba.to",
        "xdxd.to",
        "xto.to",
        "yba.to",
        "yto.to",
        "zba.to"
    ],
    ["bdsmlr.com"],
    ["bentbox.co"]
);
pub(super) fn allowed(h: &str) -> bool {
    ALL_DOMAINS.iter().any(|d| on_domain(h, d))
        || on_domain(h, "yle.fi")
        || matches!(
            h,
            "player.digiflix.video"
                | "api.frame.io"
                | "nine.mewcdn.online"
                | "hianime.to"
                | "auth.rtl.de"
                | "cdn.gateway.now-plus-prod.aws-cbc.cloud"
                | "www.kaltura.com"
                | "cdnapi.kaltura.com"
        )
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
    let bare = h.strip_prefix("www.").unwrap_or(h);
    let domain = primary(bare).or_else(|| {
        let (sub, d) = h.split_once('.')?;
        match primary(d)? {
            "ak.sv" if rx!(r"^[a-z0-9_]+$").is_match(sub) => Some("ak.sv"),
            "bdsmlr.com" if rx!(r"^[a-z0-9_-]+$").is_match(sub) => Some("bdsmlr.com"),
            _ => None,
        }
    })?;
    let p = u.path().strip_prefix('/')?;
    let valid = match domain {
        "abc.net.au" | "aventertainments.com" => !p.is_empty(),
        "abdl.st" => rx!(r"^video/[a-zA-Z0-9_-]+$").is_match(p),
        "adultdb.io" => rx!(r"^[a-z0-9-]+/$").is_match(p),
        "adultempire.com" => {
            rx!(r"^(?:unlimited/)?[0-9]+/[a-z0-9-]+\.html$").is_match(p)
                || (p.starts_with("gw/player/")
                    && param(u, "item_id").is_some_and(|s| s.parse::<u64>().is_ok()))
        }
        "ak.sv" => !p.starts_with("download"),
        "ally.sh" => rx!(r"^[a-zA-Z0-9]+$").is_match(p),
        "alphatv.gr" => rx!(r"^shows?/.+").is_match(p),
        "amateurgalore.net" => {
            rx!(r"^(?:index/video/[a-z0-9_-]+|[a-z]+/[0-9]+/[a-zA-Z0-9-]+\.html)$").is_match(p)
        }
        "anilinkz.com" => rx!(r#"^[^<>"/]+(?:/[^<>"/]+)?$"#).is_match(p),
        "animefrenzy.cc" => {
            rx!(r"^(?:anime|cartoon|watch|stream)/[a-zA-Z0-9_-]+-[0-9]+$").is_match(p)
                && param(u, "ep").is_none_or(|id| id.parse::<u64>().is_ok())
        }
        "anime-ultime.net" => rx!(r"^file-0-1/[0-9]+(?:/[a-zA-Z0-9_-]+)?$").is_match(p),
        "app.frame.io" => h == domain && u.scheme() == "https" && frame_path(p),
        "archivebate.com" => rx!(r"^(?:embed|watch)/[0-9]+$").is_match(p),
        "areena.yle.fi" => rx!(r"^[0-9]+-[0-9]+$").is_match(p),
        "audionow.de" => h != "www.plus.rtl.de" && rx!(r"^podcast/[a-z0-9-]+$").is_match(p),
        "av-th.co" => rx!(r"^[-a-z0-9%]+/?$").is_match(p),
        "avxhome.st" => avax_path(p),
        "badoinkvr.com" => rx!(r"^folder/[a-f0-9]{32}$").is_match(p),
        "bang.com" => rx!(r"^(?:dvd|video)/[a-zA-Z0-9_-]+/[a-z0-9-]+$").is_match(p),
        "bangbrosold.com" => match h {
            "members.bangbros.com" | "members.mygf.com" => {
                rx!(r"^product/[0-9]+/movie/[0-9]+$").is_match(p)
            }
            "bangbros.com" | "bangbrothers.com" | "bangbrothers.net" => {
                rx!(r"^video[0-9]+/[a-z0-9-]+$").is_match(p)
            }
            _ => false,
        },
        "bato.to" => bato_path(p),
        "bdsmlr.com" => true,
        "bentbox.co" => {
            matches!(p, "box" | "box_view")
                && u.query()
                    .is_some_and(|q| rx!(r"^[a-zA-Z0-9]+$").is_match(q))
        }
        _ => false,
    };
    valid.then_some(domain)
}
fn bato_path(p: &str) -> bool {
    rx!(r"^(?:title/[0-9]+-[a-z0-9-]+(?:/[0-9]+-(?:vol_[0-9]+-)?ch_[0-9]+)?|(?:series|chapter)/[0-9]+(?:/[^/\s]+)?)$").is_match(p)
}
#[must_use]
pub fn is_container(url: &Url) -> bool {
    site_host(url).is_some()
}
#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    let site = site_host(url)?;
    let mut u = url.clone();
    u.set_fragment(None);
    if site == "archivebate.com" {
        u.set_scheme("https").ok()?;
    }
    Some(u)
}
#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    Some(canonical(url)?.to_string())
}

fn frame_path(path: &str) -> bool {
    let Some(ids) = path.strip_prefix("reviews/") else {
        return false;
    };
    let uuid = rx!(r"^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$");
    let (review, asset) = ids.split_once('/').unwrap_or((ids, ""));
    uuid.is_match(review) && (asset.is_empty() || uuid.is_match(asset))
}
fn avax_path(p: &str) -> bool {
    !p.split_once('/').is_some_and(|(_,rest)|rest.starts_with("facet/")) && rx!(r#"^(?:go/(?:[a-f0-9]{32}/[0-9]+/?|[A-Za-z0-9_:%-]+/?|[0-9]+/[^"]+)|m/[0-9]+/.*|(?:ebooks|music|software|video|magazines|newspapers|games|graphics|misc|hraphile|comics|audiobooks|girls|tvseries|anime|sheet_music|musik|fernsehserie|zeitschriften|zeitungen|grafik|madchen|horbucher)/.+)$"#).is_match(p)
}
