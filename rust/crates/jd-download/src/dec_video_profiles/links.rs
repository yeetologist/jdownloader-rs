use super::{Url, domains, on_domain, rx};

pub(super) fn allowed(host: &str) -> bool {
    domains::ALL_DOMAINS.iter().any(|d| on_domain(host, d))
        || rx!(r"^(?:[a-z0-9-]+\.)?xhamster\d+\.(?:com|xxx|desi|one)$").is_match(host)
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
    let (sub, domain) = host
        .split_once('.')
        .filter(|(_, rest)| rest.contains('.'))
        .map_or(("", host), |(a, b)| (a, b));
    let main = domains::primary(domain).or_else(|| {
        rx!(r"^xhamster\d+\.(?:com|xxx|desi|one)$")
            .is_match(domain)
            .then_some("xhamster.com")
    })?;
    let valid_sub = match main {
        "pornhub.com" | "spankbang.com" => rx!("^(www|[a-z]{2})$").is_match(sub),
        "xhamster.com" => rx!("^[a-z0-9-]+$").is_match(sub),
        "xvideos.com" | "eporner.com" => rx!("^[a-z0-9_]+$").is_match(sub),
        "rule34video.com" | "rule34gen.com" => rx!("^[a-z0-9]+$").is_match(sub),
        _ => sub == "www",
    };
    ((sub.is_empty() || valid_sub) && valid_path(main, domain, url)).then_some(main)
}

fn valid_path(main: &str, domain: &str, url: &Url) -> bool {
    let p = url.path();
    match main {
        "pornhub.com" =>  (matches!(domain,"pornhub.com" | "pornhubpremium.com") && rx!(r"^/album/\d+/?$").is_match(p))
        || rx!(r"^/(?:shorties/[a-f0-9]+|embed/(?:ph)?[a-f0-9]+|(?:model|pornstar)/[^/]+(?:/videos(?:/upload|/trailers)?|/trailers|/photos|/gifs(?:/video|/public)?)?|users/[^/]+/(?:videos(?:/public|/favorites)?|gifs(?:/video|/public|/from_videos)?)|channels/[\w-]+(?:/videos)?|playlist/\d+)/?$").is_match(p)
        || rx!(r"^/.*\?viewkey=(?:ph)?[a-f0-9]+(?:&|$)|^/embed_player\.php\?id=\d+(?:&|$)").is_match(&url[url::Position::BeforePath..url::Position::AfterQuery]),
        "xhamster.com" => rx!(r"^/(?:photos/gallery/[a-z0-9_/-]+-\d+|my/favorites/videos(?:/[a-f0-9]{24}-[\w-]+)?|playlists/[\w-]+-[a-f0-9]{24}|users/(?:profiles/)?[^/]+(?:/videos|/favorites/videos|/photos|/shorts|/moments)?|channels/[^/]+|(?:[^/]+/)?(?:creators|celebrities|pornstars)/[^/]+(?:/videos|/photos|/shorts|/moments)?)/?$").is_match(p),
        "xh.video" => rx!("^/(embed|[a-z])/[a-z0-9]+/?$").is_match(p),
        "xvideos.com" => rx!(r"^/(?:(?:profiles|(?:pornstar-|amateur-|model-)?(?:channels|models|pornstars))/[\w-]+.*|[\w-]+|favorite/\d+/[\w-]+|account/favorites/\d+)/?$").is_match(p),
        "spankbang.com" => rx!(r"^/(?:[a-z0-9]+/(?:video|embed)/[^/]*|[a-z0-9-]+/playlist/\w+)/?$").is_match(p),
        "eporner.com" => rx!(r"^/gallery/[a-z0-9]+/[\w-]+/?$").is_match(p),
        "motherless.xxx" => rx!(r"^/(?:g/[\w%-]+(?:/[a-f0-9]+)?|g[iv]/[\w%-]+|G[a-f0-9]+(?:/[a-f0-9]+)?|G[IVG][a-f0-9]+|u/[^/]+|f/[^/]+/(?:images|galleries|videos))/?$").is_match(p),
        "porntrex.com" => rx!(r"^/(playlists|albums)/\d+/[a-z0-9-]+/$").is_match(p),
        "pornbox.com" => rx!(r"^/application/watch-page/\d+/?$").is_match(p),
        "playvids.com" | "pornflip.com" => rx!(r"^/(?:[a-z]{2}/)?[a-z0-9_-]+/[a-z0-9_-]+/?$").is_match(p),
        "manyvids.com" => rx!(r"^/(profile|video)/\d+(?:/[^/]+(?:/Store/Videos)?)?/?$").is_match(p),
        "rule34video.com" | "rule34gen.com" => rx!(r"^/(?:playlists/\d+|models)/[^/]+/?$").is_match(p),
        "missav.ws" => rx!(r"^/(?:dm\d+/)?[a-z]{2}/[a-z0-9-]+/?$").is_match(p),
        "filemoon.sx" => rx!("^/(?:d|e|[a-z]{4})/[a-z0-9]+(?:/[^/]+)?/?$").is_match(p),
        "voe.sx" => rx!("^/(?:folder/[a-z0-9]+|(?:embed-|e/)?[a-z0-9]{12}(?:/[^/]+)?)/?$").is_match(p),
        _ => false,
    }
}

#[must_use]
pub fn is_container(url: &Url) -> bool {
    site_host(url).is_some()
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    let main = site_host(url)?;
    let mut out = url.clone();
    out.set_scheme("https").ok()?;
    if main != "xvideos.com"
        || !url
            .fragment()
            .is_some_and(|f| f == "_tabRed" || rx!(r"^quickies/./\d+$").is_match(f))
    {
        out.set_fragment(None);
    }
    match main {
        "motherless.xxx" | "missav.ws" => out.set_host(Some(main)).ok()?,
        "filemoon.sx" if url.path().split('/').nth(1)?.len() == 4 => {
            out.set_path(&format!("/e/{}", url.path().get(6..)?));
        }
        "pornhub.com" => out.set_host(Some("www.pornhub.com")).ok()?,
        _ => (),
    }
    Some(out)
}

#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    let u = canonical(url)?;
    Some(format!(
        "{}://{}",
        site_host(url)?,
        u[url::Position::BeforePath..].trim_start_matches('/')
    ))
}
