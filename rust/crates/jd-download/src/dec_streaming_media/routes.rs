use super::{Url, on_domain, rx};
pub const ALL_DOMAINS: &[&str] = &[
    "lixstream.com",
    "boxlinkqrr.com",
    "boxlinksgc.com",
    "filevideopmk.com",
    "vidcloudkix.com",
    "lix0.org",
    "dood-hd.com",
    "doodmv.com",
    "doodmv.net",
    "doodtv.net",
    "doodme.org",
    "doodlix.org",
    "poopmv.com",
    "poopmv.net",
    "poopmv.org",
    "poopxy.com",
    "videymv.com",
    "videymv.net",
    "videy.tv",
    "videy.red",
    "videypro.live",
    "videyio.com",
    "videyii.co",
    "videyaio.com",
    "vdey.org",
    "vide0.me",
    "video0.me",
    "vide-q.com",
    "videq.io",
    "videqlink.org",
    "cdnvideq.net",
    "openvideoqrr.com",
    "videb.org",
    "videk.org",
    "vidbre.org",
    "vidcloudmv.org",
    "vidcloudmv.net",
    "vidcloudtv.net",
    "teramv.com",
    "teratvs.org",
    "teraboxtv.net",
    "pidey.io",
    "aidey.tv",
    "avdeq.ink",
    "doey07s.com",
    "doey07sto.com",
    "linkvideowvd.com",
    "linkvideorex.com",
    "streamkithmc.com",
    "streamkitjwj.com",
    "videotwimg.app",
    "video-twimg.xyz",
    "video-twimg.video",
    "video.twimg.org",
    "video.twlmg.org",
    "cdn.twimg.org",
    "cdn.twlmg.org",
    "twimg.org",
    "twlmg.org",
    "tw-img.video",
    "tw-img.live",
    "tvidey.tv",
    "cdn.tvidey.tv",
    "tvimg.net",
    "video.tvimg.net",
    "twimgapp.com",
    "bitchute.com",
    "aparat.com",
    "imdb.com",
    "trailers.apple.com",
    "apple.com",
    "brightcove.com",
    "bbc.com",
    "bbc.co.uk",
    "bbc.iplayer",
    "srf.ch",
    "rts.ch",
    "rsi.ch",
    "rtr.ch",
    "swissinfo.ch",
    "raiplay.it",
    "raiplay.tv",
    "rai.it",
    "rai.tv",
    "rainews.it",
    "raiplaysound.it",
    "france.tv",
    "france2.fr",
    "france4.fr",
    "france5.fr",
    "franceo.fr",
    "francetvinfo.fr",
    "pluzz.francetv.fr",
    "francetvsport.fr",
    "zoom.francetv.fr",
    "education.francetv.fr",
    "ludo.fr",
    "zouzous.fr",
    "francetv.fr",
    "rtbf.be",
    "flimmit.at",
    "flimmit.com",
];
fn domain(host: &str) -> Option<&'static str> {
    ALL_DOMAINS
        .iter()
        .copied()
        .filter(|d| on_domain(host, d))
        .max_by_key(|d| d.len())
}
fn rai(host: &str) -> bool {
    matches!(
        domain(host),
        Some("raiplay.it" | "raiplay.tv" | "rai.it" | "rai.tv" | "rainews.it" | "raiplaysound.it")
    )
}
fn swiss(host: &str) -> bool {
    matches!(
        domain(host),
        Some("srf.ch" | "rts.ch" | "rsi.ch" | "rtr.ch" | "swissinfo.ch")
    )
}
fn france(host: &str) -> bool {
    matches!(
        domain(host),
        Some(
            "france.tv"
                | "france2.fr"
                | "france4.fr"
                | "france5.fr"
                | "franceo.fr"
                | "francetvinfo.fr"
                | "pluzz.francetv.fr"
                | "francetvsport.fr"
                | "zoom.francetv.fr"
                | "education.francetv.fr"
                | "ludo.fr"
                | "zouzous.fr"
                | "francetv.fr"
        )
    )
}
pub(super) fn scope(site: &str) -> fn(&str) -> bool {
    match site {
        "lixstream.com" => |h| h == "api.lixstreamingcaio.com",
        "bitchute.com" => |h| on_domain(h, "bitchute.com"),
        "aparat.com" => |h| on_domain(h, "aparat.com"),
        "imdb.com" => |h| on_domain(h, "imdb.com"),
        "trailers.apple.com" => |h| on_domain(h, "apple.com"),
        "bbc.com" => |h| on_domain(h, "bbc.com") || on_domain(h, "bbc.co.uk"),
        "bbc.iplayer" => |h| h == "open.live.bbc.co.uk",
        "raiplay.it" => rai,
        _ if swiss(site) => |h| swiss(h) || h == "il.srgssr.ch",
        _ if france(site) => |h| france(h) || h == "k7.ftven.fr",
        "rtbf.be" => |h| on_domain(h, "rtbf.be"),
        _ => |_| false,
    }
}
pub(super) fn pages(host: &str) -> bool {
    domain(host).is_some()
        || matches!(
            host,
            "api.lixstreamingcaio.com" | "il.srgssr.ch" | "k7.ftven.fr" | "players.brightcove.net"
        )
}
#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path().len() < 2
    {
        return None;
    }
    let h = url.host_str()?;
    let d = domain(h)?;
    let www = h == d || h.strip_prefix("www.") == Some(d);
    let p = url.path().trim_end_matches('/');
    let imdb = rx!(
        r"^/(?:[a-z]{2}/)?(?:media/index/rg[0-9]+|(?:name/nm|title/tt)[0-9]+(?:/mediaindex)?|(?:name|title)/(?:nm|tt)[0-9]+/videogallery)$"
    );
    let apple = rx!(r"^/(?:trailers/[\w-]+/[\w-]+/|[a-z0-9-]+/movie/[a-z0-9-]+/id[0-9]+.*)$");
    match d {
        "bitchute.com" => ((www || h == "old.bitchute.com")
            && rx!(r"^/channel/[a-z0-9]+$").is_match(p))
        .then_some(d),
        "aparat.com" => {
            (www && rx!(r"^/(?:v/[a-z0-9]+.*|playlist/[0-9]+)$").is_match(p)).then_some(d)
        }
        "imdb.com" => (www && imdb.is_match(p)).then_some(d),
        "apple.com" | "trailers.apple.com" => (rx!(r"^[\w.]+$").is_match(h)
            && apple.is_match(url.path()))
        .then_some("trailers.apple.com"),
        "brightcove.com" => None,
        "bbc.com" | "bbc.co.uk" => www.then_some("bbc.com"),
        "bbc.iplayer" => (www && rx!(r"^/video/[a-z][a-z0-9]{7}$").is_match(p)).then_some(d),
        _ if swiss(d) => www.then_some(d),
        _ if rai(d) => Some("raiplay.it"),
        "francetv.fr" => (www && rx!(r"\.html$").is_match(p)).then_some(d),
        _ if france(d) => (!rx!(r"\.jpg$").is_match(p)
            && (www || h.split_once('.').is_some_and(|(_, base)| base == d)))
        .then_some(d),
        "rtbf.be" => (www && rx!(r"^/(?:video|auvio)/.+").is_match(url.path())).then_some(d),
        "flimmit.com" | "flimmit.at" => {
            (h == d && rx!(r"^/[a-z0-9-]+/assets/[0-9]+$").is_match(p)).then_some("flimmit.com")
        }
        _ => (www && rx!(r"^/d/[a-z0-9]{8,}$").is_match(p)).then_some("lixstream.com"),
    }
}
#[must_use]
pub fn is_container(url: &Url) -> bool {
    site_host(url).is_some()
}
#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    let site = site_host(url)?;
    let mut u = url.clone();
    u.set_scheme("https").ok()?;
    u.set_fragment(None);
    if site == "imdb.com" && rx!(r"/(?:name/nm|title/tt)[0-9]+/?$").is_match(url.path()) {
        u.set_path(&format!(
            "{}/videogallery",
            url.path().trim_end_matches('/')
        ));
    }
    Some(u)
}
#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    canonical(url).map(Into::into)
}
