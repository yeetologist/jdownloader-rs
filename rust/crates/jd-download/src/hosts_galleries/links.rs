use super::{Url, first, on_domain, rx};

pub const ALL_DOMAINS: &[&str] = &[
    "imgur.com",
    "flickr.com",
    "deviantart.com",
    "pixiv.net",
    "sankakucomplex.com",
    "imagefap.com",
    "8muses.com",
    "pichost.biz",
    "crazyshit.com",
    "livemixtapes.com",
    "gotporn.com",
    "sxyprn.com",
    "sxyprn.net",
    "rec-tube.com",
    "dirtyship.com",
];

pub(super) struct Link {
    pub host: &'static str,
    pub id: String,
    pub url: Url,
}

fn domain(h: &str) -> Option<&'static str> {
    let d = ALL_DOMAINS.iter().copied().find(|d| on_domain(h, d))?;
    let prefix = h.strip_suffix(d)?;
    let valid = match d {
        "sankakucomplex.com" => matches!(prefix, "www." | "chan." | "beta." | "idol."),
        "8muses.com" => matches!(prefix, "" | "www." | "comics."),
        "deviantart.com" => rx!(r"^(?:[a-z0-9_-]+\.)*$").is_match(prefix),
        "livemixtapes.com" => rx!(r"^(?:[a-z0-9]+\.)?$").is_match(prefix),
        _ => matches!(prefix, "" | "www."),
    };
    valid.then_some(if d == "sxyprn.net" { "sxyprn.com" } else { d })
}

fn query(u: &Url, key: &str) -> Option<String> {
    let mut pairs = u.query_pairs().filter(|(k, _)| k == key);
    let value = pairs.next()?.1.into_owned();
    pairs.next().is_none().then_some(value)
}

fn fid(host: &str, u: &Url) -> Option<String> {
    let p = u.path();
    let value = match host {
        "imgur.com" => {
            first(rx!(r"^/(?:download/)?([a-z0-9]{5}(?:[a-z0-9]{2})?)/?$"), p)
        },
        "flickr.com" => {
            first(rx!(r"^/photos/[^/]+/([0-9]+)(?:/in/(?:album-[0-9]+|gallery-[0-9]+@N[0-9]+-[0-9]+))?/?$"), p)
        },
        "deviantart.com" => {
            first(rx!(r"^/stash/([a-z0-9]+)/?$"), p)
                .or_else(|| first(rx!(r"^/(?:(?:[\w-]+/)?(?:art|journal)/[\w-]+-|[\w-]+/(?:[\w-]+/)?status(?:-update)?/)([0-9]+)/?$"), p))
        },
        "pixiv.net" if p == "/novel/show.php" => {
            return query(u, "id").filter(|s| digits(s))
        },
        "pixiv.net" if p == "/member_illust.php" => {
            return query(u, "illust_id").filter(|s| digits(s))
        },
        "pixiv.net" => {
            first(rx!(r"^/(?:[a-z]{2}/)?artworks/([0-9]+)/?$"), p)
                .or_else(|| first(rx!(r"^/ajax/illust/([0-9]+)/ugoira_meta$"), p))
        },
        "sankakucomplex.com" => {
            first(rx!(r"^/(?:[a-z]{2}/)?(?:post/show|posts)/([a-z0-9]+)/?$"), p)
        },
        "imagefap.com" if p == "/video.php" => {
            return query(u, "vid").filter(|s| digits(s))
        },
        "imagefap.com" => {
            first(rx!(r"^/photo/([0-9]+)(?:/[^/]*)?/?$"), p)
        },
        "8muses.com" => {
            first(rx!(r"^/(?:comics/)?picture/((?:[^/]+/)+[0-9]+)/?$"), p)
                .or_else(|| first(rx!(r"^/forum/(?:data/)?attachments/(.+)$"), p))
        },
        "pichost.biz" if p == "/viewer.php" => {
            return query(u, "id").filter(|s| rx!(r"^[a-z0-9_.-]+$").is_match(s))
        },
        "crazyshit.com" => {
            first(rx!(r"^/cnt/(?:medias|pics)/([0-9]+)(?:-[a-z0-9_-]+)?/?$"), p)
                .or_else(|| first(rx!(r"^/(?:memes|shitshow)/([0-9]+)-[a-z0-9_-]*/?$"), p))
        },
        "livemixtapes.com" => {
            first(rx!(r"^/download/(?:mp3/)?([0-9]+)/[a-z0-9-]+\.html$"), p)
                .or_else(|| first(rx!(r"^/mixtape/([^/]+)/?$"), p))
                .or_else(|| first(rx!(r"^/play/([0-9]+)/?$"), p))
        },
        "gotporn.com" => {
            first(rx!(r"^/(?:[a-z0-9-]+/video-|video/)([0-9]+)/?$"), p)
        },
        "sxyprn.com" => {
            first(rx!(r"^/post/([0-9a-f]{13})(?:\.html)?$"), p)
        },
        "rec-tube.com" => {
            first(rx!(r"^/watch/([0-9]+)/$"), p)
        },
        "dirtyship.com" => {
            first(rx!(r"^/([a-z0-9-]+)/$"), p)
        },
        _ => None,
    };
    value.map(str::to_owned)
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit())
}

pub(super) fn parse(input: &Url) -> Option<Link> {
    if !matches!(input.scheme(), "http" | "https")
        || input.port().is_some()
        || input.password().is_some()
        || !input.username().is_empty()
    {
        return None;
    }
    let host = domain(input.host_str()?)?;
    let id = fid(host, input)?;
    let mut url = input.clone();
    url.set_scheme("https").ok()?;
    url.set_fragment(None);
    url.set_query(None);
    match host {
        "imgur.com" => url = Url::parse(&format!("https://imgur.com/download/{id}")).ok()?,
        "sankakucomplex.com" => {
            url = Url::parse(&format!("https://chan.sankakucomplex.com/posts/{id}")).ok()?;
        }
        "pixiv.net" if input.path() == "/novel/show.php" => {
            url.set_query(Some(&format!("id={id}")));
        }
        "pixiv.net" if !input.path().ends_with("/ugoira_meta") => {
            url = Url::parse(&format!("https://www.pixiv.net/en/artworks/{id}")).ok()?;
        }
        "imagefap.com" if input.path() == "/video.php" => url.set_query(Some(&format!("vid={id}"))),
        "pichost.biz" => url.set_query(Some(&format!("id={id}"))),
        "sxyprn.com" => url.set_host(Some(host)).ok()?,
        _ => {}
    }
    Some(Link { host, id, url })
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    Some(parse(url)?.url)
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
pub fn link_id(url: &Url) -> Option<String> {
    let Link { host, id, url } = parse(url)?;
    if host == "pichost.biz" {
        return Some(id);
    }
    let suffix = if host == "livemixtapes.com" {
        match url.path() {
            p if p.starts_with("/play/") && url.host_str() == Some("club.livemixtapes.com") => {
                "direct"
            }
            p if p.starts_with("/mixtape/") => "download_mixtape",
            p if p.starts_with("/download/") && !p.starts_with("/download/mp3/") => {
                "download_album"
            }
            _ => "download_single",
        }
    } else {
        ""
    };
    Some(format!("{host}://{id}{suffix}"))
}

pub(super) fn pages(site: &str) -> fn(&str) -> bool {
    match site {
        "imgur.com" => |h| on_domain(h, "imgur.com"),
        "flickr.com" => |h| on_domain(h, "flickr.com"),
        "deviantart.com" => |h| on_domain(h, "deviantart.com"),
        "pixiv.net" => |h| on_domain(h, "pixiv.net"),
        "sankakucomplex.com" => |h| on_domain(h, "sankakucomplex.com") || h == "sankakuapi.com",
        "imagefap.com" => |h| on_domain(h, "imagefap.com"),
        "8muses.com" => |h| on_domain(h, "8muses.com"),
        "pichost.biz" => |h| on_domain(h, "pichost.biz"),
        "crazyshit.com" => |h| on_domain(h, "crazyshit.com"),
        "livemixtapes.com" => |h| on_domain(h, "livemixtapes.com"),
        "gotporn.com" => |h| on_domain(h, "gotporn.com"),
        "sxyprn.com" => |h| on_domain(h, "sxyprn.com") || on_domain(h, "sxyprn.net"),
        "rec-tube.com" => |h| on_domain(h, "rec-tube.com"),
        "dirtyship.com" => |h| on_domain(h, "dirtyship.com"),
        _ => |_| false,
    }
}
pub(super) fn allowed(site: &str, h: &str) -> bool {
    pages(site)(h)
        || match site {
            "flickr.com" => on_domain(h, "staticflickr.com") || on_domain(h, "flickrstatic.com"),
            "deviantart.com" => on_domain(h, "wixmp.com") || on_domain(h, "deviantart.net"),
            "pixiv.net" => on_domain(h, "pximg.net"),
            "imagefap.com" => on_domain(h, "imagefapusercontent.com") || on_domain(h, "fap.to"),
            "gotporn.com" => on_domain(h, "hardsextube.com"),
            _ => false,
        }
}
