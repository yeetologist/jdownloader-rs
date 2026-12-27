use super::{Error, Url, first, on_domain, rx, validate};

pub const ALL_DOMAINS: &[&str] = &[
    "sexbot.com",
    "efukt.com",
    "bundestag.de",
    "pornhd.com",
    "sexyandfunny.com",
    "trannytube.tv",
    "9gag.com",
    "dnbshare.com",
    "flyflv.com",
    "animegalleries.net",
    "bigholestube.com",
    "porn.se",
    "sexfilmer.nu",
    "fondsfinanz.de",
    "hoodamateurs.com",
    "mangatown.com",
    "ti1ca.com",
];

pub(super) fn allowed(site: &str, h: &str) -> bool {
    on_domain(h, site)
        || match site {
            "porn.se" => on_domain(h, "sexfilmer.nu"),
            "9gag.com" => on_domain(h, "9cache.com"),
            "fondsfinanz.de" => {
                rx!(r"^(?:[a-z0-9.-]+\.)?s3(?:[.-][a-z0-9-]+)?\.amazonaws\.com$").is_match(h)
            }
            _ => false,
        }
}
pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub fid: String,
    pub key: String,
    pub fallback: String,
}

fn identity<'a>(site: &str, u: &'a Url) -> Option<&'a str> {
    let p = u.path();
    let re = match site {
        "sexbot.com" if rx!(r"^/embed/").is_match(p) => rx!(r"^/embed/([0-9]+)/?$"),
        "sexbot.com" => rx!(r"^/video/([0-9]+)/[a-z0-9-]+$"),
        "efukt.com" => {
            return first(rx!(r"^/([0-9]+)[a-z0-9_-]+\.html$"), p).or_else(|| {
                first(
                    rx!(r"^/(?:out|view\.gif)\.php\?id=([0-9]+)$"),
                    &u[url::Position::BeforePath..url::Position::AfterQuery],
                )
            });
        }
        "bundestag.de" if rx!(r"^/mediathek.+").is_match(&u[url::Position::BeforePath..]) => {
            return first(rx!(r"ids=([0-9]+)"), u.as_str())
                .or_else(|| first(rx!(r"id=([0-9]+)"), u.as_str()))
                .or(Some(""));
        }
        "pornhd.com" => {
            return first(rx!(r"^/videos/([0-9]+)/[a-z0-9-]+$"), p)
                .or_else(|| first(rx!(r"^/video/embed/([0-9]+)$"), p));
        }
        "sexyandfunny.com" => {
            return first(rx!(r"^/watch_video/[a-z0-9_-]+_([0-9]+)\.html$"), p).or_else(|| {
                first(
                    rx!(r"^/image_gallery/[a-z0-9_-]+_([0-9]+)_[0-9]+\.html$"),
                    p,
                )
            });
        }
        "trannytube.tv" => {
            return first(rx!(r"^/(?:[a-z]{2}/)?movies/([0-9]+)/[a-z0-9-]+$"), p)
                .or_else(|| first(rx!(r"^/(?:[a-z]{2}/)?embed/([0-9]+)$"), p));
        }
        "9gag.com" => rx!(r"^/[^/]+/([a-z0-9]+)$"),
        "dnbshare.com" if u.query().is_none() && u.fragment().is_none() => {
            rx!(r"^/download/([^/]*?(?:\.mp3|\.html))$")
        }
        "flyflv.com" => {
            return first(rx!(r"^/movies/([0-9]+)(?:/[a-z0-9_-]+)?$"), p)
                .or_else(|| first(rx!(r"^/movies/player/([0-9]+)$"), p));
        }
        "animegalleries.net" => rx!(r"^/img/([0-9]+)$"),
        "bigholestube.com" => rx!(r"^/([a-z0-9_-]+)/$"),
        "porn.se" => rx!(r"^/videos/[a-z0-9-]+-([0-9]+)\.html$"),
        "fondsfinanz.de" => rx!(r"^/film/v([0-9]+)$"),
        "hoodamateurs.com" => rx!(r"^/([0-9]+)/[a-z0-9_-]+/[a-z0-9-]*$"),
        "mangatown.com" => rx!(r"^/manga/([^/]+/c[0-9]+/[0-9]+)\.html$"),
        "ti1ca.com" => rx!(r"^/[a-z0-9]+-(.*)\.html$"),
        _ => return None,
    };
    first(re, p)
}
fn fallback(site: &str, p: &str, fid: &str) -> String {
    let slug = match site {
        "sexbot.com" | "pornhd.com" | "flyflv.com" => {
            first(rx!(r"^/(?:videos?|movies)/[0-9]+/(.+)$"), p)
        }
        "sexyandfunny.com" => first(rx!(r"^/image_gallery/(.+)_[0-9]+_[0-9]+\.html$"), p)
            .or_else(|| first(rx!(r"^/watch_video/(.+)_[0-9]+\.html$"), p)),
        "porn.se" => first(rx!(r"^/videos/(.+)-[0-9]+\.html$"), p),
        "hoodamateurs.com" => first(rx!(r"^/[0-9]+/([^/]+)"), p),
        "dnbshare.com" => return fid.trim_end_matches(".html").to_owned(),
        "bigholestube.com" | "9gag.com" => return fid.to_owned(),
        _ => None,
    };
    let name = slug.unwrap_or(fid).replace('-', " ");
    if site == "pornhd.com" {
        rx!(r" on pornhd.*$").replace_all(&name, "").into_owned()
    } else {
        name
    }
}
pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    let h = url.host_str().ok_or(Error::InvalidUrl)?;
    let site = match h.strip_prefix("www.").unwrap_or(h) {
        "sexfilmer.nu" => "porn.se",
        s if rx!(r"^(?:[a-z0-9_]+\.)*dnbshare\.com$").is_match(s) => "dnbshare.com",
        s => ALL_DOMAINS
            .iter()
            .copied()
            .find(|d| *d == s)
            .ok_or(Error::InvalidUrl)?,
    };
    if !matches!(url.scheme(), "http" | "https") || url.port().is_some() {
        return Err(Error::InvalidUrl);
    }
    let original = url.to_string();
    url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    validate(site, &url)?;
    let fid = identity(site, &url).ok_or(Error::InvalidUrl)?.to_owned();
    let fallback = fallback(site, url.path(), &fid);
    let key = if matches!(site, "dnbshare.com" | "ti1ca.com")
        || fid.is_empty()
        || site == "efukt.com" && url.path().eq_ignore_ascii_case("/out.php")
    {
        original
    } else {
        format!("{site}://{fid}")
    };
    if site == "flyflv.com" || site == "trannytube.tv" && rx!(r"/embed/").is_match(url.path()) {
        let suffix = if site == "flyflv.com" {
            ""
        } else {
            "/dummy-slug"
        };
        url = Url::parse(&format!("https://www.{site}/movies/{fid}{suffix}"))
            .map_err(|_| Error::InvalidUrl)?;
    }
    if site != "bundestag.de" {
        url.set_fragment(None);
    }
    Ok(Link {
        site,
        url,
        fid,
        key,
        fallback,
    })
}
#[must_use]
pub fn site_host(url: &str) -> Option<&'static str> {
    parse(url).ok().map(|l| l.site)
}
#[must_use]
pub fn is_file(url: &str) -> bool {
    site_host(url).is_some()
}
pub fn canonical(url: &str) -> Result<String, Error> {
    Ok(parse(url)?.url.into())
}
pub fn link_id(url: &str) -> Result<String, Error> {
    Ok(parse(url)?.key)
}
