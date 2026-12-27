use super::{Url, first, on_domain, param, rx};

macro_rules! domains {
    ($($base:literal $(| $alias:literal)*),+ $(,)?) => {
        pub const ALL_DOMAINS: &[&str] = &[$($base, $($alias,)*)+];
        fn family(h: &str) -> Option<&'static str> {
            $(if on_domain(h, $base) $(|| on_domain(h, $alias))* { return Some($base); })+
            None
        }
        pub(super) fn scope(site: &str) -> fn(&str) -> bool {
            match site {
                $($base => |h| family(h) == Some($base) || extra_host($base, h),)+
                _ => |_| false,
            }
        }
    }
}
domains!(
    "soundcloud.com" | "snd.sc",
    "bandcamp.com",
    "mixcloud.com",
    "jamendo.com" | "jamen.do",
    "audiomack.com",
    "vimeo.com",
    "vimeopro.com",
    "dailymotion.com" | "dai.ly",
    "twitch.tv" | "twitchtv.com",
    "tiktok.com",
    "redgifs.com",
    "bilibili.com",
    "nicovideo.jp",
    "coub.com"
);

pub(super) const TIKTOK_API: &str = "api22-normal-c-useast2a.tiktokv.com";
fn extra_host(site: &str, h: &str) -> bool {
    match site {
        "vimeopro.com" => h == "player.vimeo.com",
        "tiktok.com" => h == TIKTOK_API,
        "soundcloud.com" => on_domain(h, "sndcdn.com"),
        _ => false,
    }
}
pub(super) fn allowed(h: &str) -> bool {
    family(h).is_some() || h == TIKTOK_API || on_domain(h, "sndcdn.com")
}
pub(super) fn media(h: &str) -> bool {
    allowed(h)
        || [
            "bcbits.com",
            "mixcloud.co",
            "dmcdn.net",
            "vimeocdn.com",
            "ttvnw.net",
            "tiktokcdn.com",
            "hdslb.com",
        ]
        .iter()
        .any(|d| on_domain(h, d))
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
    let site = family(h)?;
    let host = h.strip_prefix("www.").map_or(h, |s| s);
    let p = u.path().trim_end_matches('/');
    let valid = match site {
        "soundcloud.com" => {
            sound(u, h, p)
        },
        "bandcamp.com" => rx!(r"^(?:[\w-]+\.)?bandcamp\.com$").is_match(h)
            && (rx!(r"^/(album|track)/[\w-]+$|^/EmbeddedPlayer(?:\.html)?.*/(?:album|track)=\d+").is_match(p)
            || (h != site && matches!(p, "" | "/music")) || (p.is_empty() && numeric(u, "show"))),
        "mixcloud.com" => {
            host == site && (rx!(r"^/[^/]+(?:/[^/]+)?$").is_match(p) && (p != "/widget/iframe" || param(u, "feed").is_some()))
        },
        "jamendo.com" => {
            matches!(host, "jamendo.com" | "jamen.do") && rx!(r"^/(?:[a-z]{2}/)?(?:(?:artist|album|playlist)/\d+(?:/[a-z0-9-]+)?|list/a\d+|user/\d+(?:/[a-z0-9-]+(?:/favorites)?)?)$").is_match(p)
        },
        "audiomack.com" => {
            host == site && rx!(r"^/(?:(?:embed\d-album|(?:embed/)?(?:album|playlist))/[\w-]+|[\w-]+/(?:album|playlist))/[\w-]+$").is_match(p)
        },
        "vimeo.com" => {
            vimeo(u, h, p)
        },
        "vimeopro.com" => {
            h == site && rx!(r"^/[^/]+/[^/]+(?:/video/\d+)?$").is_match(p)
        },
        "dailymotion.com" => {
            matches!(host, "dailymotion.com" | "dai.ly" | "geo.dailymotion.com" | "geo.dai.ly") && !p.is_empty()
        },
        "twitch.tv" => {
            twitch(u, h, p)
        },
        "tiktok.com" => {
            matches!(h, "tiktok.com" | "www.tiktok.com" | "vm.tiktok.com" | "vt.tiktok.com") && !p.is_empty() || h == "m.tiktok.com" && rx!(r"^/v/\d+\.html$").is_match(p)
        },
        "redgifs.com" => {
            matches!(h, "www.redgifs.com" | "redgifs.com" | "v3.redgifs.com") && rx!(r"^/(?:users/[\w.-]+|niches/[\w-]+|(?:(?:watch|ifr)/)?[a-z0-9]+)$").is_match(p)
        },
        "bilibili.com" => {
            host == site && rx!(r"^/(video/av\d+|bangumi/(play|media)/.+)$").is_match(p)
        },
        "nicovideo.jp" => {
            host == site && rx!(r"^/(user/\d+/)?mylist/\d+$").is_match(p)
        },
        "coub.com" => {
            host == site && rx!(r"^/[^/]+$").is_match(p) && !rx!(r"^/(view|embed)").is_match(p)
        },
        _ => false
    };
    valid.then_some(site)
}
fn numeric(u: &Url, k: &str) -> bool {
    param(u, k).is_some_and(|s| rx!(r"^\d+$").is_match(&s))
}
fn sound(u: &Url, h: &str, p: &str) -> bool {
    match h {
        "www.snd.sc" | "snd.sc" | "on.soundcloud.com" => {
            rx!(r"^/[a-z0-9]+$").is_match(p)
        },
        "api.soundcloud.com" => {
            rx!(r"^/tracks/\d+$").is_match(p) || rx!(r"^/playlists/\d+$").is_match(p) && param(u, "secret_token").is_some()
        },
        "soundcloud.com" | "www.soundcloud.com" | "m.soundcloud.com" => {
            !p.is_empty() && !rx!(r"^/(tour|signup|logout|login|premium|messages|settings|imprint|community-guidelines|videos|terms-of-use|sounds|jobs|press|mobile|search|upload|people|dashboard)(/|$)").is_match(p)
        },
        _ => false
    }
}
fn vimeo(u: &Url, h: &str, p: &str) -> bool {
    match h {
        "player.vimeo.com" => {
            rx!(r"^/(?:video|external)/\d+(?:/config|\.[^/]+\.(?:mp4|mov|wmv|avi|flv|m3u8))?$").is_match(p) || rx!(r"^/play/\d+$").is_match(p) && u.query().is_some()
        },
        "vimeo.com" | "www.vimeo.com" => {
            rx!(r"^/(?:\d+(?:/[a-f0-9]{2,})?|(?:[a-z]{2}/)?channels/[\w-]+/\d+|manage/videos/\d+|[\w-]+/videos|ondemand/[\w-]+(?:/\d+)?|groups/[\w-]+(?:/videos/\d+)?|[a-z0-9]+/review/\d+/[a-f0-9]{2,}|showcase/\d+(?:/embed|/video/\d+)?|shortest/[^/]+)$").is_match(p)
        },
        _ => false
    }
}
fn twitch(u: &Url, h: &str, p: &str) -> bool {
    if h == "clips.twitch.tv" {
        return if p == "/embed" {
            param(u, "clip").is_some()
        } else {
            rx!(r"^/[a-z0-9_-]+$").is_match(p)
        };
    }
    rx!(r"^(?:(?:www|[a-z]{2}|secure|m)\.)?(?:twitchtv\.com|twitch\.tv)$").is_match(h)
        && !p.starts_with("/directory")
        && (rx!(r"^/(?:videos/\d+|[^/]+/(?:videos|(?:b|c|v|video)/\d+|clip/[a-z0-9_-]+))$")
            .is_match(p)
            || p == "/archive/archive_popout" && numeric(u, "id"))
}
#[must_use]
pub fn is_container(u: &Url) -> bool {
    site_host(u).is_some()
}
#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    let site = site_host(url)?;
    let mut u = url.clone();
    u.set_scheme("https").ok()?;
    u.set_fragment(None);
    if site == "vimeo.com"
        && u.path().starts_with("/play/")
        && let Some(s) = param(&u, "s")
        && let Some(n) = first(rx!(r"^(\d+)(?:_|$)"), &s)
    {
        return Url::parse(&format!("https://vimeo.com/{n}")).ok();
    }
    if site == "twitch.tv" {
        if let Some(n) = first(rx!(r"/(?:v|video|videos)/(\d+)/?$"), u.path())
            .map(str::to_owned)
            .or_else(|| {
                (u.path() == "/archive/archive_popout")
                    .then(|| param(&u, "id"))
                    .flatten()
            })
        {
            return Url::parse(&format!("https://twitch.tv/videos/{n}")).ok();
        }
        if let Some(clip) = first(rx!(r"/clip/([\w-]+)"), u.path())
            .map(str::to_owned)
            .or_else(|| (u.path() == "/embed").then(|| param(&u, "clip")).flatten())
            .filter(|s| rx!(r"^[\w-]+$").is_match(s))
        {
            return Url::parse(&format!("https://clips.twitch.tv/{clip}")).ok();
        }
    }
    Some(u)
}
#[must_use]
pub fn link_id(u: &Url) -> Option<String> {
    canonical(u).map(Into::into)
}
