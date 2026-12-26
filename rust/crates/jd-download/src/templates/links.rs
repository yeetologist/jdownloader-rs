use super::{Url, first, rx};

const XVIDEOS: &[&str] = &[
    "xvideos.com",
    "xvideos.es",
    "xvideos2.com",
    "xvideos2.es",
    "xvideos3.com",
    "xvideos3.es",
    "xvideos4.com",
    "xvideos5.com",
    "xvideos.red",
    "haysex.biz",
    "xvv1deos.com",
];
const XNXX: &[&str] = &["xnxx.com", "xnxx.cc"];
const FC2: &[&str] = &["video.fc2.com", "xiaojiadianvideo.asia", "jinniumovie.be"];
const IMAGES: &[&str] = &[
    "imgdrive.net",
    "imgadult.com",
    "imgwallet.com",
    "imgtaxi.com",
    "acidimg.cc",
];
const PASTES: &[&str] = &["anotepad.com", "pastebin.com", "paste2.org"];

pub const ALL_DOMAINS: &[&str] = &[
    "anotepad.com",
    "pastebin.com",
    "paste2.org",
    "xvideos.com",
    "xvideos.es",
    "xvideos2.com",
    "xvideos2.es",
    "xvideos3.com",
    "xvideos3.es",
    "xvideos4.com",
    "xvideos5.com",
    "xvideos.red",
    "haysex.biz",
    "xvv1deos.com",
    "xnxx.com",
    "xnxx.cc",
    "xnxx.gold",
    "video.fc2.com",
    "xiaojiadianvideo.asia",
    "jinniumovie.be",
    "video.laxd.com",
    "imgdrive.net",
    "imgadult.com",
    "imgwallet.com",
    "imgtaxi.com",
    "acidimg.cc",
];

pub(super) struct Link {
    pub host: &'static str,
    pub id: String,
    pub url: Url,
}

fn domain(host: &str) -> Option<&'static str> {
    ALL_DOMAINS.iter().copied().find(|d| {
        if host == *d {
            return true;
        }
        let Some(prefix) = host.strip_suffix(d).and_then(|s| s.strip_suffix('.')) else {
            return false;
        };
        if XVIDEOS.contains(d) || XNXX.contains(d) || *d == "xnxx.gold" {
            !prefix.is_empty()
                && prefix
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        } else {
            prefix == "www" && (IMAGES.contains(d) || PASTES.contains(d))
        }
    })
}

fn video_id<'a>(host: &str, path: &'a str) -> Option<&'a str> {
    if host == "xvideos.com" {
        first(rx!(r"^/video\.([a-z0-9]+)/"), path)
            .or_else(|| first(rx!(r"^/video([0-9]+)/"), path))
            .or_else(|| first(rx!(r"^/embedframe/([a-z0-9]+)$"), path))
            .or_else(|| {
                first(
                    rx!(r"^/[a-z0-9-]+/(?:upload|pornstar|model)/[\w-]+/([0-9]+)/[^/]+$"),
                    path,
                )
            })
    } else {
        first(rx!(r"^/video-([a-z0-9-]+)/[^/]+$"), path).or_else(|| {
            (host == "xnxx.com")
                .then(|| first(rx!(r"^/embedframe/([0-9]+)$"), path))
                .flatten()
        })
    }
    .or_else(|| {
        if host == "xnxx.gold" {
            None
        } else {
            first(
                rx!(r"^/prof-video-click/upload/[\w-]+/([a-z0-9-]+)/[\w-]+$"),
                path,
            )
        }
    })
}

fn parse_path<'a>(host: &str, path: &'a str) -> Option<&'a str> {
    match host {
        "anotepad.com" => first(rx!(r"^/notes/([a-z0-9]+)$"), path),
        "pastebin.com" => first(
            rx!(r"^/(?:(?:download|raw)\.php\?i=|(?:raw|dl|print|report)/)?([a-z0-9]{2,})$"),
            path,
        ),
        "paste2.org" => first(rx!(r"^/([a-z0-9]+)$"), path),
        "video.fc2.com" => first(
            rx!(r"^/(?:[a-z]{2}/)?(?:a/)?(?:content/|flv2\.swf\?i=)([a-z0-9_]+)$"),
            path,
        ),
        "video.laxd.com" => first(rx!(r"^/(?:en/)?a/content/([a-z0-9_]+)$"), path),
        "xvideos.com" | "xnxx.com" | "xnxx.gold" => video_id(host, path),
        _ => first(
            rx!(r"^/img-([a-z0-9]+)[a-z0-9_-]*(?:\.jpe?g)?(?:\.html)?$"),
            path,
        )
        .or_else(|| first(rx!(r"^/dlimg\.php\?id=([a-z0-9]+)$"), path)),
    }
}

pub(super) fn parse(url: &Url) -> Option<Link> {
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || url.password().is_some()
        || !url.username().is_empty()
    {
        return None;
    }
    let d = domain(url.host_str()?)?;
    let host = if XVIDEOS.contains(&d) {
        "xvideos.com"
    } else if XNXX.contains(&d) {
        "xnxx.com"
    } else if FC2.contains(&d) {
        "video.fc2.com"
    } else {
        d
    };
    let path = &url[url::Position::BeforePath..url::Position::AfterQuery];
    let id = parse_path(host, path)?;
    let path = match host {
        "pastebin.com" => format!("/{id}"),
        "video.fc2.com" if path.contains("flv2.swf") => path.replace("flv2.swf?i=", "content/"),
        _ if path.starts_with("/dlimg.php") => format!("/img-{id}.html"),
        _ => path.to_owned(),
    };
    let prefix = if matches!(host, "xvideos.com" | "xnxx.com") {
        "www."
    } else {
        ""
    };
    let url = Url::parse(&format!("https://{prefix}{host}{path}")).ok()?;
    Some(Link {
        host,
        id: id.to_owned(),
        url,
    })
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
pub fn canonical(url: &Url) -> Option<Url> {
    Some(parse(url)?.url)
}

#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    let link = parse(url)?;
    Some(format!("{}://{}", link.host, link.id))
}

pub(super) fn pages(host: &str) -> fn(&str) -> bool {
    match host {
        "video.fc2.com" => |h| h == "video.fc2.com",
        "video.laxd.com" => |h| h == "video.laxd.com",
        "xvideos.com" => |h| domain(h).is_some_and(|d| XVIDEOS.contains(&d)),
        "xnxx.com" => |h| domain(h).is_some_and(|d| XNXX.contains(&d)),
        "xnxx.gold" => |h| domain(h) == Some("xnxx.gold"),
        "pastebin.com" => |h| domain(h) == Some("pastebin.com"),
        "anotepad.com" => |h| domain(h) == Some("anotepad.com"),
        "paste2.org" => |h| domain(h) == Some("paste2.org"),
        _ => |h| domain(h).is_some_and(|d| IMAGES.contains(&d)),
    }
}
