use super::{Url, first, on_domain, rx};

pub const ALL_DOMAINS: &[&str] = &[
    "hqq.tv",
    "hqq.watch",
    "waaw.tv",
    "youku.com",
    "porn.com",
    "trendyporn.com",
    "wickedsick.tv",
    "tranny.one",
    "drpornofilme.com",
    "filmikiporno.tv",
    "heureporno.com",
    "muchoporno.xxx",
    "pornodoido.com",
    "serviporno.com",
    "koloporno.com",
    "videosection.com",
    "hentai.animestigma.com",
    "upload18.to",
    "upload18.com",
    "upload18.org",
    "playrandom.click",
    "playfree.cyou",
    "playfree.sbs",
    "servustv.com",
    "servus.com",
    "pm-wissen.com",
    "vixeo.io",
    "peestream.com",
    "peeplayer.com",
    "manyvids.com",
    "streamcl.click",
    "feemoo.com",
    "feimaoyun.com",
];

pub(super) struct Link {
    pub host: &'static str,
    pub fid: String,
    pub url: Url,
}

impl Link {
    pub fn id(&self) -> String {
        format!("{}://{}", self.host, self.fid)
    }
}

#[must_use]
pub fn is_file(url: &Url) -> bool {
    parse(url).is_some()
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
pub fn link_id(url: &Url) -> Option<String> {
    Some(parse(url)?.id())
}

pub(super) fn clean(url: &Url) -> bool {
    url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url
            .host_str()
            .is_some_and(|h| h.split('.').all(|s| !s.is_empty()))
}

fn param(url: &Url, key: &str) -> Option<String> {
    let mut values = url.query_pairs().filter(|(k, _)| k == key);
    let value = values.next()?.1;
    (!value.is_empty() && values.next().is_none()).then(|| value.into_owned())
}

pub(super) fn primary(domain: &'static str) -> &'static str {
    match domain {
        "hqq.watch" | "waaw.tv" => "hqq.tv",
        "upload18.com" | "upload18.org" | "playrandom.click" | "playfree.cyou" | "playfree.sbs" => {
            "upload18.to"
        }
        "servus.com" => "servustv.com",
        "peeplayer.com" => "peestream.com",
        "feimaoyun.com" => "feemoo.com",
        _ => domain,
    }
}

fn identity(url: &Url, host: &str, sub: &str) -> Option<String> {
    let path = url.path().strip_suffix('/').unwrap_or_else(|| url.path());
    let pattern = match host {
        "youku.com" if sub == "k" && path.starts_with("/player/getFlvPath/") => {
            rx!(r"/fileid/([a-f0-9-]+)(?:/|$)")
        }
        "youku.com" if !sub.is_empty() && path.starts_with("/playlist/m3u8") => {
            let id = param(url, "psid")?;
            return rx!(r"^[a-f0-9]{32}$").is_match(&id).then_some(id);
        }
        "porn.com" if !sub.contains('-') => rx!(r"^/videos/(?:[a-z0-9-]*-|embed/)([0-9]+)$"),
        "videosection.com" if matches!(sub, "" | "www") || rx!(r"^[a-z]{2}$").is_match(sub) => {
            rx!(r"^/(?:video|embed)/([0-9]+)$")
        }
        "upload18.to" => rx!(r"^/play/index/([a-z0-9]{12})$"),
        "hentai.animestigma.com"
            if url.fragment() == Some("hentai.animestigma.com-direct") && !path.is_empty() =>
        {
            return Some(path.trim_start_matches('/').to_owned());
        }
        _ if !matches!(sub, "" | "www") => return None,
        "hqq.tv" if !path.is_empty() => {
            return param(url, "vid")
                .or_else(|| param(url, "v"))
                .or_else(|| Some(path.trim_start_matches('/').to_owned()));
        }
        "trendyporn.com" => rx!(r"^/embed/([0-9]+)$"),
        "wickedsick.tv" => rx!(r"^/(?:[a-z]{2}/)?video/([0-9]+)$"),
        "tranny.one" => rx!(r"^/view/([0-9]+)$"),
        "drpornofilme.com" => rx!(r"^/filme/([^/]+)$"),
        "filmikiporno.tv" | "koloporno.com" => rx!(r"^/filmy/([a-z0-9_-]+)$"),
        "heureporno.com" | "serviporno.com" => rx!(r"^/videos?/([a-z0-9_-]+)$"),
        "muchoporno.xxx" => rx!(r"^/(?:videos|ver)/([a-z0-9_-]+)$"),
        "pornodoido.com" => rx!(r"^/video/([a-z0-9_-]+)$"),
        "servustv.com" | "pm-wissen.com" => {
            let id =
                first(rx!(r"^/(?:de|at)/page/([a-z0-9-]+)/[a-z0-9-]+$"), path).or_else(|| {
                    first(
                        rx!(r"^/(?:(?:.*/)?(?:videos|v)|(?:de|at)/p/[^/]+)/([a-z0-9-]+)$"),
                        path,
                    )
                })?;
            return Some(id.to_ascii_uppercase());
        }
        "vixeo.io" => rx!(r"^/[ev]/([a-z0-9]{12})$"),
        "peestream.com" => rx!(r"^/[ev]/([a-z0-9]+)$"),
        "manyvids.com" => rx!(r"^/Video/([0-9]+)(?:/[^/]+)?$"),
        "streamcl.click" => rx!(r"^/play/([a-z0-9]+)\.html$"),
        "feemoo.com" if path.starts_with("/file-") => rx!(r"^/file-([0-9]+)\.html$"),
        "feemoo.com" => rx!(r"^/(?:[^/]+/)?s/([a-z0-9]+)$"),
        _ => return None,
    };
    first(pattern, path).map(str::to_owned)
}

pub(super) fn parse(input: &Url) -> Option<Link> {
    if !clean(input) || !matches!(input.scheme(), "http" | "https") {
        return None;
    }
    let full = input.host_str()?;
    let domain = ALL_DOMAINS.iter().copied().find(|d| on_domain(full, d))?;
    let host = primary(domain);
    let sub = full.strip_suffix(domain)?.trim_end_matches('.');
    if !rx!(r"^[a-z0-9-]*$").is_match(sub) {
        return None;
    }
    let mut url = input.clone();
    url.set_scheme("https").ok()?;
    if host != "hentai.animestigma.com" {
        url.set_fragment(None);
    }
    let fid = if domain == "waaw.tv" {
        if !sub.is_empty() || url.path() != "/watch_video.php" {
            return None;
        }
        let id = param(&url, "v")?;
        if !rx!(r"^[a-z0-9]+$").is_match(&id) {
            return None;
        }
        url = Url::parse(&format!(
            "https://hqq.watch/player/embed_player.php?vid={id}"
        ))
        .ok()?;
        id
    } else if host == "trendyporn.com"
        && matches!(sub, "" | "www")
        && url.path().starts_with("/video/")
    {
        first(rx!(r"^/video/[a-z0-9-]*-([0-9]+)\.html$"), url.path())?.to_owned()
    } else {
        identity(&url, host, sub)?
    };
    let target = match host {
        "trendyporn.com" if url.path().starts_with("/embed/") => {
            Some(format!("www.trendyporn.com/video/-{fid}.html"))
        }
        "videosection.com" => Some(format!("{host}/video/{fid}")),
        "peestream.com" | "vixeo.io" => Some(format!("{host}/e/{fid}")),
        "upload18.to" => Some(format!("{host}/play/index/{fid}")),
        "muchoporno.xxx" => Some(format!("{host}/videos/{fid}/")),
        "feemoo.com" => Some(format!("www.{host}{}", url.path())),
        _ => None,
    };
    if let Some(target) = target {
        url = Url::parse(&format!("https://{target}")).ok()?;
    }
    Some(Link { host, fid, url })
}
