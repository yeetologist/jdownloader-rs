use super::{Url, first, on_domain, rx};

pub const ALL_DOMAINS: &[&str] = &[
    "pbs.org",
    "myspass.de",
    "highporn.net",
    "tanix.net",
    "japanhub.net",
    "thatav.net",
    "javhub.net",
    "chauthanh.info",
    "zbigz.com",
    "fakku.net",
    "mediadelivery.net",
    "discuss.eroscripts.com",
    "heavy-r.com",
    "forum.xda-developers.com",
    "4share.vn",
    "hearthis.at",
    "imx.to",
    "khinsider.com",
    "filedon.co",
    "youpic.com",
];

pub(super) struct Link {
    pub host: &'static str,
    pub fid: String,
    pub url: Url,
}

pub(super) fn allowed(site: &str, h: &str) -> bool {
    on_domain(h, site)
        || match site {
            "myspass.de" => on_domain(h, "vanilla-ott.com") || on_domain(h, "myspasscdn.de"),
            "highporn.net" | "tanix.net" | "japanhub.net" | "thatav.net" | "javhub.net" => {
                on_domain(h, "openhub.tv")
            }
            "khinsider.com" => on_domain(h, "vgr-assets.com"),
            "hearthis.at" => on_domain(h, "hearthis.app"),
            "forum.xda-developers.com" => on_domain(h, "xda-developers.com"),
            _ => false,
        }
}

pub(super) fn pages(site: &str) -> fn(&str) -> bool {
    macro_rules! sites {
        ($($name:literal),*) => {match site {
            $($name=>|h|on_domain(h,$name),)*
            "highporn.net"|"tanix.net"|"japanhub.net"|"thatav.net"=>|h|matches!(h.strip_prefix("www.").unwrap_or(h),"highporn.net"|"tanix.net"|"japanhub.net"|"thatav.net"|"play.openhub.tv"),
            _=>|_|false
        }};
    }
    sites!(
        "pbs.org",
        "myspass.de",
        "javhub.net",
        "chauthanh.info",
        "mediadelivery.net",
        "heavy-r.com",
        "forum.xda-developers.com",
        "4share.vn",
        "hearthis.at",
        "imx.to",
        "khinsider.com",
        "filedon.co",
        "youpic.com"
    )
}

pub(super) fn parse(input: &Url) -> Option<Link> {
    if !matches!(input.scheme(), "https" | "http")
        || !input.username().is_empty()
        || input.password().is_some()
        || input.port().is_some()
    {
        return None;
    }
    let h = input.host_str()?;
    let bare = h.strip_prefix("www.").unwrap_or(h);
    let site = match h {
        "video.pbs.org" | "player.pbs.org" => "pbs.org",
        "api.zbigz.com" => "zbigz.com",
        "books.fakku.net" if input.scheme() == "https" => "fakku.net",
        "iframe.mediadelivery.net" => "mediadelivery.net",
        "downloads.khinsider.com" => "khinsider.com",
        "www.up.4share.vn" | "up.4share.vn" => "4share.vn",
        _ if rx!(r"^\w+\.imx\.to$").is_match(h) => "imx.to",
        _ if matches!(bare, "fakku.net" | "mediadelivery.net" | "khinsider.com")
            || (bare != h
                && matches!(bare, "discuss.eroscripts.com" | "forum.xda-developers.com")) =>
        {
            return None;
        }
        _ => ALL_DOMAINS.iter().copied().find(|d| *d == bare)?,
    };
    let mut url = input.clone();
    url.set_scheme("https").ok()?;
    if site != "mediadelivery.net" {
        url.set_fragment(None);
    }
    let fid = identity(site, input)?;
    match site {
        "filedon.co" => url = Url::parse(&format!("https://filedon.co/view/{fid}")).ok()?,
        "imx.to" => url = Url::parse(&format!("https://imx.to/i/{fid}")).ok()?,
        "4share.vn" => url = Url::parse(&format!("https://4share.vn/f/{fid}")).ok()?,
        "myspass.de" if input.path() == "/player" => {
            url = Url::parse(&format!("https://www.myspass.de/player/0/{fid}")).ok()?;
        }
        "heavy-r.com" if input.path().trim_end_matches('/') == format!("/video/{fid}") => {
            url.set_path(&format!("/video/{fid}/x/"));
        }
        "forum.xda-developers.com" => url.set_query(Some(&format!("id={fid}"))),
        "highporn.net" | "tanix.net" | "japanhub.net" | "thatav.net" | "javhub.net" => {
            url.set_host(Some(site)).ok()?;
        }
        _ => {}
    }
    Some(Link {
        host: site,
        url,
        fid,
    })
}

fn identity(site: &str, url: &Url) -> Option<String> {
    let p = url.path();
    let h = url.host_str()?;
    let query = |key: &str| {
        url.query_pairs()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
            .filter(|v| rx!(r"^[0-9]+$").is_match(v))
    };
    let id = match site {
        "pbs.org" if h == "player.pbs.org" => first(rx!(r"^/[a-z]+/([0-9]+)/?$"), p),
        "pbs.org" if h == "video.pbs.org" => first(rx!(r"^/video/([0-9]+)/?$"), p),
        "pbs.org" => {
            first(rx!(r"^/video/([0-9]+)/?$"), p).or_else(|| p.get(1..).filter(|s| !s.is_empty()))
        }
        "myspass.de" if p == "/player" => return query("video"),
        "myspass.de" => first(rx!(r"^/player/(?:[^/]+/)*[a-z0-9-]+/([0-9]+)/?$"), p),
        "highporn.net" | "tanix.net" | "japanhub.net" | "thatav.net" => {
            first(rx!(r"^/video/([0-9]+)(?:/[a-z0-9-]+)?/?$"), p)
        }
        "javhub.net" => first(rx!(r"^/play/([\w-]+)(?:/[a-z0-9-]+)?/?$"), p),
        "chauthanh.info" => first(
            rx!(
                r"^/(animeDownload/(?:download|new)/[0-9]+/[^/]+/[^/]+|animeOST/download/[\w-]+/[\w.-]+|[a-z]+/download/.+\.html)$"
            ),
            p,
        ),
        "zbigz.com" if h == "api.zbigz.com" => first(rx!(r"^/v1/storage/get/([a-f0-9]+)$"), p),
        "zbigz.com" => first(rx!(r"^/file/([a-z0-9]+/[0-9]+)$"), p),
        "fakku.net" => first(rx!(r"^/images/manga/([^/]+/.+)$"), p),
        "mediadelivery.net" => first(rx!(r"^/embed/([0-9]+/[a-f0-9-]+)$"), p),
        "discuss.eroscripts.com" => first(rx!(r"^/uploads/([\w/-]+(?:\.[\w.-]+)?)$"), p),
        "heavy-r.com" => first(rx!(r"^/video/([0-9]+)(?:/[^/]*)?/?$"), p),
        "forum.xda-developers.com" if p == "/devdb/project/dl/" => return query("id"),
        "4share.vn" => first(rx!(r"^/f/([a-z0-9]{16,})$"), p),
        "hearthis.at" => {
            let (artist, track) = p.strip_prefix('/')?.trim_end_matches('/').split_once('/')?;
            if artist.is_empty()
                || rx!(r"^(categories|_|data:image|hc|podcast)$").is_match(artist)
                || rx!(r"^(live|0|hc|podcast)$").is_match(track)
                || !rx!(r"^[a-z0-9.-]+$").is_match(track)
            {
                return None;
            }
            return Some(format!("{artist} - {track}"));
        }
        "imx.to" => first(
            rx!(r"^/(?:u/)?[it]/[0-9]+/[0-9]+/[0-9]+/([a-z0-9]+)\.[a-z]+$"),
            p,
        )
        .or_else(|| first(rx!(r"^/(?:i/|img-)([a-z0-9]+)$"), p)),
        "khinsider.com" => first(rx!(r"^/([^/]+/album/[^/]+/[^/]+)$"), p),
        "filedon.co" => first(rx!(r"^/(?:view|embed)/([a-z0-9]+)$"), p),
        "youpic.com" => first(rx!(r"^/[\w-]+/[0-9]{15,}/([0-9]{15,})$"), p)
            .or_else(|| first(rx!(r"^/image/([0-9]+)(?:/[\w-]+)?$"), p)),
        _ => None,
    }?;
    Some(id.to_owned())
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    Some(parse(url)?.url)
}
#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    Some(parse(url)?.host)
}
#[must_use]
pub fn is_file(url: &Url) -> bool {
    parse(url).is_some()
}
#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    let link = parse(url)?;
    Some(format!("{}://{}", link.host, link.fid))
}
