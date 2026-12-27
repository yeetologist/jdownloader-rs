use super::{Url, on_domain, rx};
pub const ALL_DOMAINS: &[&str] = &[
    "myspace.com",
    "mywikifeet.com",
    "myzuka.club",
    "myzuka.ru",
    "myzuka.org",
    "myzuka.fm",
    "myzuka.me",
    "naughtyblog.my",
    "naughtyblog.org",
    "naughtyblog.co",
    "naughtyblog.me",
    "nablog.org",
    "naughtyblog.st",
    "naughtyamerica.com",
    "newgrounds.com",
    "newlunarrepublic.fr",
    "scene-rls.com",
    "scene-rls.net",
    "nfile.cc",
    "nifteam.info",
    "nima4k.org",
    "2ch.io",
    "anonym.to",
    "hiderefer.com",
    "blankrefer.com",
    "anon.click",
    "lolinez.com",
    "nullrefer.com",
    "redirect.am",
    "relinker.org",
    "href.li",
    "novelcool.com",
    "newalbumreleases.net",
    "nzbking.com",
    "odrive.com",
    "oii.io",
    "153news.net",
    "1ink.cc",
    "1link.live",
    "cuturl.cc",
    "upmovies.to",
    "123enjoy.net",
    "onefootball.com",
    "onefootball.tv",
    "onlyspanking.video",
    "onlyspanking.org",
    "opendrive.com",
    "od.lk",
    "oracle.com",
    "orangedox.com",
];
pub(super) fn wrapper(site: &str) -> bool {
    matches!(
        site,
        "2ch.io"
            | "anon.click"
            | "relinker.org"
            | "anonym.to"
            | "hiderefer.com"
            | "blankrefer.com"
            | "lolinez.com"
            | "nullrefer.com"
            | "redirect.am"
            | "href.li"
    )
}
pub(super) fn blog(site: &str) -> bool {
    matches!(
        site,
        "naughtyblog.my"
            | "naughtyblog.org"
            | "naughtyblog.co"
            | "naughtyblog.me"
            | "nablog.org"
            | "naughtyblog.st"
    )
}
fn accepts(site: &str, p: &str) -> bool {
    let re = match site {
        "myspace.com" => rx!(r"^/[^/]+/photos/?$"),
        "mywikifeet.com" => rx!(r"^/sets/[0-9]+/?$"),
        "myzuka.club" | "myzuka.ru" | "myzuka.org" | "myzuka.fm" | "myzuka.me" => {
            rx!(r"^/(?:[a-z]{2}/)?Album/[0-9]+(?:/[a-z0-9-]+)?/?$")
        }
        s if blog(s) => {
            return rx!(r"^/[a-z0-9-]+/?$").is_match(p)
                && !rx!(r"^/(?:webmasters|contact)").is_match(p);
        }
        "naughtyamerica.com" => rx!(r"^/scene/[a-z0-9-]+-[0-9]+$"),
        "newgrounds.com" => rx!(r"^/(?:art|audio|games|movies)(?:/view/[\w-]+/[\w-]+)?/?$"),
        "newlunarrepublic.fr" => rx!(r"^/(episodes|films)/.+"),
        "scene-rls.com" | "scene-rls.net" => rx!(r"^/view/[0-9]+$"),
        "nfile.cc" => rx!(r"^/[a-z0-9]+(?:/[^/]*)?$"),
        "nifteam.info" => {
            return rx!(r"^/(?:link\.php\?file=|Multimedia/\?Anime=).+").is_match(p)
                && !rx!(r"\?Anime=Homepage").is_match(p);
        }
        "nima4k.org" => rx!(r"^/(release|go)/[0-9]+/.+"),
        "2ch.io" | "anon.click" | "relinker.org" => rx!(r"^/.+"),
        s if wrapper(s) => rx!(r"^/\?.+"),
        "novelcool.com" => rx!(r"^/(?:chapter/[a-z0-9-]+/[0-9]+/?|novel/[\w-]+\.html)$"),
        "newalbumreleases.net" => rx!(r"^/[0-9]+/[a-z0-9-]+/?$"),
        "nzbking.com" => rx!(r"^/details(?::|%3a)[a-f0-9]{24}$"),
        "odrive.com" => rx!(r"^/(?:s/[a-f0-9-]+|folder/.+)(?:\?password=.*)?$"),
        "oii.io" => rx!(r"^/[a-z0-9]{2,}$"),
        "153news.net" => rx!(r"^/watch_video\.php?.*"),
        "1ink.cc" | "1link.live" | "cuturl.cc" => rx!(r"^/[a-z0-9]+$"),
        "upmovies.to" | "123enjoy.net" => rx!(r"^/watch/.+\.html?$"),
        "onefootball.com" | "onefootball.tv" => rx!(r"^/(?:[a-z]{2}/)?clips/[a-z0-9]+$"),
        "onlyspanking.video" | "onlyspanking.org" => {
            rx!(r"^/(?:[0-9]+-[\w-]+\.html|vfile/[a-z0-9]{12})$")
        }
        "opendrive.com" => rx!(r"^/folders\?[a-z0-9]+$"),
        "od.lk" => rx!(r"^/(?:fl|s)/[a-z0-9]+(?:\?folderpath=[a-z0-9_/+=%-]+)?$"),
        "oracle.com" => rx!(
            r"^/(?:ols/course/[a-z0-9-]+/\d+/\d+/\d+|ords/training/DL4_EKITDOCUMENT\.getPDF\?p_url=[^&]+)$"
        ),
        "orangedox.com" => rx!(r"^/[a-z0-9]+(?:/[^?#]+)?$"),
        _ => return false,
    };
    re.is_match(p)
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
    let s = ALL_DOMAINS.iter().copied().find(|s| on_domain(h, s))?;
    let prefix = h.strip_suffix(s)?.trim_end_matches('.');
    let valid = match s {
        "newgrounds.com" | "novelcool.com" => rx!(r"^\w*$").is_match(prefix),
        "scene-rls.com" | "scene-rls.net" => prefix == "nfo",
        "onefootball.com" | "onefootball.tv" => matches!(prefix, "" | "tv"),
        "naughtyamerica.com" => matches!(prefix, "www" | "tour" | "members"),
        "oracle.com" => prefix == "learn",
        "orangedox.com" => matches!(prefix, "dl" | "www.dl"),
        "od.lk" => prefix.is_empty(),
        _ => matches!(prefix, "" | "www"),
    };
    (valid && accepts(s, &u[url::Position::BeforePath..url::Position::AfterQuery])).then_some(s)
}
#[must_use]
pub fn is_container(u: &Url) -> bool {
    site_host(u).is_some()
}
#[must_use]
pub fn canonical(u: &Url) -> Option<Url> {
    let site = site_host(u)?;
    let mut v = u.clone();
    if !wrapper(site) {
        v.set_scheme("https").ok()?;
        if !blog(site) || v.fragment() != Some("nocaptcha") {
            v.set_fragment(None);
        }
    }
    if site.starts_with("myzuka.") {
        v.set_host(Some("myzuka.club")).ok()?;
    }
    Some(v)
}
#[must_use]
pub fn link_id(u: &Url) -> Option<String> {
    let mut v = canonical(u)?;
    if v.host_str().is_some_and(|h| on_domain(h, "odrive.com")) {
        v.set_query(None);
    }
    Some(v.into())
}
