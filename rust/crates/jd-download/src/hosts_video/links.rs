use super::{Url, first, on_domain, rx};

macro_rules! sites {
    ($($main:literal $(| $alias:literal)*),+ $(,)?) => {
        pub const ALL_DOMAINS: &[&str] = &[$($main, $($alias,)*)+];
        pub(super) fn pages(host: &str) -> fn(&str) -> bool {
            match host {
                $($main => |d| belongs($main, d) || ($main == "beeg.com" && d == "store.externulls.com"),)+
                _ => |_| false,
            }
        }
        fn primary(domain: &str) -> Option<&'static str> {
            match domain {
                $($main $(| $alias)* => Some($main),)+
                _ if numbered(domain) => Some("xhamster.com"),
                _=>None
            }
        }
    }
}
sites! {
    "streamable.com",
    "bitchute.com",
    "hanime.tv",
    "turbo.cr" | "turbovid.cr" | "saint.to" | "saint2.su" | "saint2.cr",
    "yourupload.com" | "yucache.net",
    "redtube.com" | "redtube.cn.com" | "redtube.tv" | "redtube.com.br",
    "youporn.com" | "youpornru.com" | "youporngay.com" | "yourporn.sexy",
    "tube8.com" | "tube8.es" | "tube8.fr",
    "spankbang.com" | "spankbang.party",
    "tnaflix.com",
    "beeg.com",
    "eporner.com",
    "pornhub.com" | "pornhub.org" | "pornhubpremium.com" | "pornhubpremium.org",
    "xhamster.com"
        | "xhamster.xxx"
        | "xhamster.desi"
        | "xhamster.one"
        | "xhamster1.desi"
        | "xhamster2.desi"
        | "xhamster3.desi"
        | "xhamster46.desi"
        | "openxh.com"
        | "openxh1.com"
        | "openxh2.com"
        | "megaxh.com"
        | "xhvid.com"
        | "xhbranch5.com"
        | "xhamster.tv"
        | "airportxh.life"
        | "xhsay.life"
        | "xhaccess.com"
        | "xhopen.com"
        | "zbnu.live"
        | "faphouse.com"
        | "faphouse2.com"
        | "ter.onl"
        | "xhamsterpremium.com"
        | "xh.video",
}

fn numbered(domain: &str) -> bool {
    rx!(r"^xhamster[0-9]+\.(com|xxx|desi|one)$").is_match(domain)
}

pub(super) fn page_host(domain: &str) -> Option<&'static str> {
    primary(domain).or_else(|| primary(domain.split_once('.')?.1))
}

pub(super) fn belongs(host: &str, domain: &str) -> bool {
    ALL_DOMAINS
        .iter()
        .any(|d| primary(d) == Some(host) && on_domain(domain, d))
        || host == "xhamster.com"
            && (numbered(domain) || domain.split_once('.').is_some_and(|(_, d)| numbered(d)))
}

pub(super) struct Link {
    pub host: &'static str,
    pub id: String,
    pub url: Url,
}

fn domain(url: &Url) -> Option<(&'static str, &str)> {
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let raw = url.host_str()?;
    if let Some(host) = primary(raw) {
        return Some((host, ""));
    }
    let (sub, d) = raw.split_once('.')?;
    let host = primary(d)?;
    let valid = sub == "www"
        || match host {
            "bitchute.com" => sub == "old",
            "beeg.com" => sub == "beta",
            "turbo.cr" | "eporner.com" | "tnaflix.com" | "xhamster.com" => {
                rx!(r"^[a-z0-9_-]+$").is_match(sub)
            }
            "streamable.com" | "hanime.tv" | "yourupload.com" => false,
            _ => rx!(r"^[a-z]{2}$").is_match(sub) || host == "redtube.com" && sub == "embed",
        };
    valid.then_some((host, sub))
}

fn query<'a>(url: &'a Url, key: &str) -> Option<&'a str> {
    url.query()?
        .split('&')
        .filter_map(|p| p.split_once('='))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v)
}

fn identity<'a>(host: &str, sub: &str, url: &'a Url) -> Option<&'a str> {
    let path = url.path().trim_end_matches('/');
    match host {
        "streamable.com" => first(rx!(r"^/(?:e/)?([a-z0-9_-]+)$"), path),
        "bitchute.com" => first(rx!(r"^/(?:video|embed)/([a-z0-9_-]+)$"), path),
        "hanime.tv" => first(rx!(r"^/videos/hentai/([a-z0-9-]+)$"), path),
        "turbo.cr" if path == "/api/download.php" => {
            first(rx!(r"^([a-z0-9_/%+=-]+)$"), query(url, "file")?)
        }
        "turbo.cr" => first(rx!(r"^/(?:embed|v)/([a-z0-9_-]+)$"), path)
            .or_else(|| first(rx!(r"^/d/([a-z0-9_/%+=-]+)$"), url.path())),
        "yourupload.com" if path == "/download" => first(rx!(r"^([0-9]+)$"), query(url, "file")?),
        "yourupload.com" => first(rx!(r"^/(?:embed|watch)/([a-z0-9]+)$"), path),
        "redtube.com" if sub == "embed" => first(rx!(r"^([0-9]{4,})$"), query(url, "id")?),
        "redtube.com" => first(rx!(r"^/([0-9]{4,})$"), path),
        "youporn.com" => first(rx!(r"^/(?:watch|embed)/([0-9]+)(?:/[a-z0-9-]+)?$"), path),
        "tube8.com" => first(rx!(r"^/.+/([0-9]+)$"), path),
        "spankbang.com" => first(rx!(r"^/([a-z0-9]+)/(?:video|embed)(?:/[^/]+)?$"), path),
        "tnaflix.com"
            if matches!(
                path,
                "/view_video.php" | "/embedding_player/embedding_feed.php"
            ) =>
        {
            first(rx!(r"^([a-z0-9]+)$"), query(url, "viewkey")?)
        }
        "tnaflix.com" => first(rx!(r"/video/?([0-9]+)$"), path),
        "beeg.com" => {
            if !path.starts_with("/-")
                && !rx!(r"^/[0-9]{8,}$").is_match(path)
                && !rx!(r"^[0-9]+-[0-9]+$").is_match(query(url, "t")?)
            {
                return None;
            }
            first(rx!(r"^/-?0*([0-9]+)$"), path)
        }
        "eporner.com" => first(
            rx!(r"^/(?:video-|hd-porn/|embed/|photo/)([a-z0-9_]+)(?:/[^/]+)?$"),
            path,
        )
        .or_else(|| {
            first(
                rx!(r"^/dload/([a-z0-9_]+)/[0-9]+/[0-9]+-[0-9]+p(?:-av1)?\.mp4$"),
                path,
            )
        }),
        "pornhub.com" if matches!(path, "/view_video.php" | "") => {
            first(rx!(r"^((?:ph)?[0-9a-f]+)$"), query(url, "viewkey")?)
        }
        "pornhub.com" if path == "/embed_player.php" => {
            first(rx!(r"^([0-9]+)$"), query(url, "id")?)
        }
        "pornhub.com" => first(rx!(r"^/(?:embed|shorties)/((?:ph)?[0-9a-f]+)$"), path)
            .or_else(|| first(rx!(r"^/(?:photo|(?:embed)?gif)/([0-9]+)$"), path)),
        "xhamster.com" if matches!(path, "/embed.php" | "/xembed.php") => {
            first(rx!(r"^([a-z0-9-]+)$"), query(url, "video")?)
        }
        "xhamster.com" if url.host_str() == Some("xh.video") => {
            first(rx!(r"^/[a-z]/([a-z0-9]+)$"), path)
        }
        "xhamster.com" => first(
            rx!(r"^/(?:[a-z]{2}/)?(?:videos|shorts|moments)/(?:[a-z0-9_-]+-)?([a-z0-9_]+)$"),
            path,
        )
        .or_else(|| first(rx!(r"^/movies/([0-9]+)/[^/]+\.html$"), path))
        .or_else(|| first(rx!(r"^/embed/([a-z0-9-]+)$"), path)),
        _ => None,
    }
}

pub(super) fn parse(input: &Url) -> Option<Link> {
    let (host, sub) = domain(input)?;
    let id = identity(host, sub, input)?.to_owned();
    let path = input.path();
    let target = match host {
        "streamable.com" => format!("streamable.com/{id}"),
        "bitchute.com" => format!("www.bitchute.com/video/{id}/"),
        "hanime.tv" => format!("hanime.tv/videos/hentai/{id}"),
        "yourupload.com" if path.starts_with("/download") => {
            format!("www.yourupload.com/download?file={id}")
        }
        "yourupload.com" => format!("www.yourupload.com/watch/{id}"),
        "redtube.com" => format!("www.redtube.com/{id}"),
        "youporn.com" => format!("www.youporn.com/watch/{id}/"),
        "tube8.com" => format!("www.tube8.com/porn-video/{id}/"),
        "spankbang.com" => format!("spankbang.com/{id}/video/"),
        "tnaflix.com" if rx!(r"\.php$").is_match(path) => {
            format!("www.tnaflix.com/view_video.php?viewkey={id}")
        }
        "eporner.com" if !path.starts_with("/photo/") => format!("www.eporner.com/video-{id}/"),
        "pornhub.com" if path.starts_with("/embed/") || query(input, "viewkey").is_some() => {
            format!("www.pornhub.com/view_video.php?viewkey={id}")
        }
        "xhamster.com" => {
            let original = input.host_str()?;
            let domain = if sub.is_empty() {
                original
            } else {
                original.split_once('.')?.1
            };
            let domain = match domain {
                "airportxh.life" | "xhamsterpremium.com" => "xhamster.com",
                _ => domain,
            };
            if matches!(path, "/embed.php" | "/xembed.php")
                || path.starts_with("/embed/")
                || sub == "m"
            {
                format!("{domain}/videos/{id}")
            } else {
                format!("{domain}{path}")
            }
        }
        "beeg.com" => format!("beeg.com{path}"),
        _ => format!("{}{path}", input.host_str()?),
    };
    let mut url = Url::parse(&format!("https://{target}")).ok()?;
    if (host == "turbo.cr" && path == "/api/download.php") || path == "/embed_player.php" {
        url.set_query(input.query());
    }
    if host == "beeg.com"
        && let Some(t) = query(input, "t")
        && rx!(r"^[0-9]+-[0-9]+$").is_match(t)
    {
        url.set_query(Some(&format!("t={t}")));
    }
    Some(Link { host, id, url })
}

#[must_use]
pub fn is_file(url: &Url) -> bool {
    parse(url).is_some()
}
#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    Some(parse(url)?.host)
}
#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    Some(parse(url)?.url)
}
impl Link {
    pub fn key(&self) -> String {
        if self.host == "tnaflix.com" {
            return format!("{}{}", self.host, self.id);
        }
        let kind = match self.url.path().split('/').nth(1) {
            Some("photo") => "photo/",
            Some("gif" | "embedgif") => "gif/",
            _ => "",
        };
        format!("{}://{kind}{}", self.host, self.id)
    }
}
#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    Some(parse(url)?.key())
}
