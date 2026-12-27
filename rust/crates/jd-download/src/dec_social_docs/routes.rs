use super::{Url, on_domain, query, rx};

pub const ALL_DOMAINS: &[&str] = &[
    "api.pinterest.com",
    "e.issuu.com",
    "facebook.com",
    "fb.watch",
    "instagram.com",
    "issuu.com",
    "odnoklassniki.ru",
    "ok.ru",
    "photos.app.goo.gl",
    "photos.google.com",
    "pin.it",
    "pinterest.at",
    "pinterest.co.uk",
    "pinterest.com",
    "pinterest.de",
    "pinterest.es",
    "pinterest.fr",
    "pinterest.it",
    "pinterest.se",
    "scribd.com",
    "slideshare.net",
    "t.co",
    "tmblr.co",
    "tumblr.com",
    "twitter.com",
    "vk.cc",
    "vk.com",
    "vk.ru",
    "vkontakte.com",
    "vkontakte.ru",
    "vkvideo.ru",
    "x.com",
];

pub(super) fn allowed(host: &str) -> bool {
    matches!(host, "reader3.isu.pub" | "cdn.syndication.twimg.com")
        || ALL_DOMAINS.iter().any(|d| on_domain(host, d))
}

#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let host = url.host_str()?;
    let domain = ALL_DOMAINS.iter().copied().find(|d| on_domain(host, d))?;
    let prefix = host.strip_suffix(domain)?.trim_end_matches('.');
    let plain = matches!(prefix, "" | "www");
    let p = url.path().trim_end_matches('/');
    let site = match domain {
        "api.pinterest.com"
            if prefix.is_empty() && rx!(r"^/url_shortener/[a-z0-9]+/redirect$").is_match(p) =>
        {
            "pin.it"
        }
        "t.co" | "tmblr.co" | "vk.cc" | "pin.it" | "photos.app.goo.gl"
            if plain && rx!(r"^/[a-z0-9]+$").is_match(p) =>
        {
            domain
        }
        "fb.watch" if plain && rx!(r"^/[\w-]+$").is_match(p) => domain,
        "instagram.com" if plain && instagram(url, p) => domain,
        "twitter.com" | "x.com" if (plain || prefix == "mobile") && twitter(p) => "x.com",
        "tumblr.com" if !on_domain(host, "media.tumblr.com") && (!plain || !p.is_empty()) => domain,
        d if d.starts_with("pinterest.")
            && (plain || rx!(r"^[a-z]{2}$").is_match(prefix))
            && !p.is_empty()
            && !p.starts_with("/ideas/") =>
        {
            "pinterest.com"
        }
        "facebook.com" if (plain || prefix == "m") && !p.is_empty() => domain,
        "vk.ru" | "vk.com" | "vkontakte.com" | "vkontakte.ru" | "vkvideo.ru"
            if !prefix.contains('.')
                && !p.is_empty()
                && !rx!(r"^/(doc[-\d]+_[-\d]+|picturelink|audiolink)").is_match(p) =>
        {
            "vk.ru"
        }
        "ok.ru" | "odnoklassniki.ru" if ok_path(p) => "ok.ru",
        "scribd.com" if rx!(r"^/(?:collections|user)/\d+/[^/]+$").is_match(p) => domain,
        "slideshare.net"
            if !p.starts_with("/category/")
                && rx!(r"^/(slideshow/[\w-]+/\d+|[\w-]+/[\w-]+)$").is_match(p) =>
        {
            domain
        }
        "issuu.com" if plain && rx!(r"^/[\w.-]+/docs/[\w.-]+$").is_match(p) => domain,
        "e.issuu.com"
            if prefix.is_empty()
                && p == "/embed.html"
                && url
                    .fragment()
                    .is_some_and(|v| rx!(r"^\d+/\d+$").is_match(v)) =>
        {
            "issuu.com"
        }
        "photos.google.com"
            if prefix.is_empty()
                && rx!(r"^/share/[\w-]+$").is_match(p)
                && query(url, "key").is_some_and(|k| rx!(r"^[\w-]+$").is_match(&k)) =>
        {
            domain
        }
        _ => return None,
    };
    Some(site)
}

fn twitter(p: &str) -> bool {
    rx!(r"^/(?:i/)?(?:cards/tfw/v1/\d+|user/\d+|videos/tweet/\d+|broadcasts/[\w-]+)$").is_match(p)
        || rx!(r"^/(?:i/)?[\w-]+(?:/status/\d+(?:/.*)?|/media|/likes)?$").is_match(p)
}

fn ok_path(p: &str) -> bool {
    rx!(r"^/(?:video|videoembed|web-api/video/moviePlayer|live)/\d+(?:-\d+)?$").is_match(p)
        || rx!(r"^/(?:profile/\d+/)?(?:video/c\d+|album/\d+)$").is_match(p)
}

fn instagram(url: &Url, p: &str) -> bool {
    if matches!(p, "/accounts" | "/explore" | "/p" | "/reel" | "/stories") {
        return false;
    }
    rx!(r"^/(?:[\w.]+/)?(?:p|tv|reels?)/[\w-]+$").is_match(p)
        || rx!(r"^/(?:stories/[\w.]+(/\d+)?|explore/tags/[^/]+|[\w.]+(/(saved.*|tagged|reels))?)$")
            .is_match(p)
        || p == "/explore/search/keyword" && query(url, "q").is_some()
}

#[must_use]
pub fn is_container(url: &Url) -> bool {
    site_host(url).is_some()
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    let site = site_host(url)?;
    let mut out = url.clone();
    out.set_scheme("https").ok()?;
    if url.host_str() != Some("e.issuu.com") {
        out.set_fragment(None);
    }
    if matches!(site, "x.com" | "ok.ru") {
        out.set_host(Some(site)).ok()?;
    }
    Some(out)
}

#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    let url = canonical(url)?;
    Some(format!(
        "{}://{}",
        url.host_str()?.trim_start_matches("www."),
        url[url::Position::BeforePath..].trim_start_matches('/')
    ))
}
