use super::{Error, Url, first, on_domain, rx, validate};

pub const ALL_DOMAINS: &[&str] = &[
    "seedr.cc",
    "softpedia.com",
    "uplodash.com",
    "uploda.sh",
    "youjizz.com",
    "coolrom.com",
    "coolrom.com.au",
    "girlfriendvideos.com",
    "ivoox.com",
    "app.frame.io",
    "getshared.com",
    "top4top.io",
    "top4top.net",
    "pixabay.com",
    "youtv.de",
    "oboom.io",
    "worldclips.ru",
    "mega.dp.ua",
    "mega2.dp.ua",
    "mega2.cc",
    "turboviplay.com",
    "emturbovid.com",
];

fn primary(domain: &'static str) -> &'static str {
    match domain {
        "uploda.sh" => "uplodash.com",
        "coolrom.com.au" => "coolrom.com",
        "top4top.net" => "top4top.io",
        "mega2.dp.ua" | "mega2.cc" => "mega.dp.ua",
        "emturbovid.com" => "turboviplay.com",
        _ => domain,
    }
}

pub(super) fn allowed(site: &str, h: &str) -> bool {
    ALL_DOMAINS
        .iter()
        .any(|d| primary(d) == site && on_domain(h, d))
        || match site {
            "app.frame.io" => on_domain(h, "frame.io") || on_domain(h, "frameio.net"),
            "softpedia.com" => on_domain(h, "softpedia-secure-download.com"),
            _ => false,
        }
}

fn host(h: &str) -> Option<&'static str> {
    let domain = ALL_DOMAINS.iter().copied().find(|d| on_domain(h, d))?;
    let site = primary(domain);
    let prefix = h.strip_suffix(domain)?;
    let ok = match site {
        "app.frame.io" => prefix.is_empty(),
        "ivoox.com" => rx!(r"^(?:[a-z]+\.)?$").is_match(prefix),
        _ => {
            matches!(prefix, "" | "www.")
                || matches!(
                    (site, prefix),
                    ("worldclips.ru", "dev.")
                        | ("softpedia.com", "drivers.")
                        | ("top4top.io", "up.")
                )
        }
    };
    ok.then_some(site)
}

pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub key: String,
    pub fid: String,
}

fn identify(site: &str, u: &Url) -> Option<String> {
    let p = u.path();
    let re = match site {
        "seedr.cc" => {
            let q = &u[url::Position::BeforePath..url::Position::AfterQuery];
            return first(rx!(r"^/download/file/([0-9]+)$"), q)
                .or_else(|| {
                    first(
                        rx!(r"^/download/archive/([a-f0-9]+)\?token=[a-f0-9]+&exp=[0-9]+$"),
                        q,
                    )
                })
                .map(str::to_owned);
        }
        "softpedia.com" => {
            return first(rx!(r"^/get/.+/([^/]*)\.shtml$"), p)
                .or_else(|| first(rx!(r"^/progDownload/(.*?)-download-[0-9]+\.s?html$"), p))
                .map(str::to_owned);
        }
        "uplodash.com" => rx!(r"^/([a-z0-9]{4,})$"),
        "youjizz.com" => {
            return first(rx!(r"^/videos/embed/([0-9]+)$"), p)
                .or_else(|| first(rx!(r"^/videos/.*?-([0-9]+)\.html$"), p))
                .map(str::to_owned);
        }
        "coolrom.com" => rx!(r"^/roms/[^/]+/([0-9]+)/[^/]+\.php$"),
        "girlfriendvideos.com" => rx!(r"^/members/[a-z0-9]/([a-z0-9_-]+/[0-9]+)\.php$"),
        "ivoox.com" => rx!(r"^/(?:[a-z]{2}/)?[a-z0-9-]+audios-mp3_rf_([0-9]+)_[0-9]+\.html$"),
        "app.frame.io" => rx!(
            r"^/reviews/([a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12})/?(?:[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12})?$"
        ),
        "getshared.com" => rx!(r"^/([a-z0-9]{8})$"),
        "top4top.io" => rx!(r"^/downloadf-([a-z0-9-]+)\.html$"),
        "pixabay.com" => rx!(
            r"^/(?:en/)?(?:(?:photos|gifs|illustrations|vectors|images/download)/)?[a-z0-9-]+-([0-9]+)/?$"
        ),
        "youtv.de" => rx!(r"^/tv-sendungen/([0-9]+)(?:-[a-z0-9-]+)?$"),
        "oboom.io" => rx!(r"^/file/([a-z0-9_-]+)(?:/[^/]+)?$"),
        "worldclips.ru" => rx!(r#"^/clips/([^<>"/]*/[^<>"/]+)$"#),
        "mega.dp.ua" => {
            let c = rx!(r"^/(?:[a-z]{2}/)?f/([0-9]+)/([a-f0-9]{32})$").captures(p)?;
            return Some(format!("{}{}", c.get(1)?.as_str(), c.get(2)?.as_str()));
        }
        "turboviplay.com" => rx!(r"^/t/([a-z0-9]{10,})$"),
        _ => return None,
    };
    first(re, p).map(str::to_owned)
}

pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    let site = url.host_str().and_then(host).ok_or(Error::InvalidUrl)?;
    if url.scheme() != "https"
        && (url.scheme() != "http" || matches!(site, "seedr.cc" | "app.frame.io"))
    {
        return Err(Error::InvalidUrl);
    }
    url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    validate(site, &url)?;
    url.set_fragment(None);
    let fid = identify(site, &url).ok_or(Error::InvalidUrl)?;
    if site != "seedr.cc" {
        url.set_query(None);
    }
    let path = url.path();
    let replacement = match site {
        "worldclips.ru" if url.host_str() == Some("dev.worldclips.ru") => {
            Some(format!("https://worldclips.ru{path}"))
        }
        "top4top.io" => Some(format!("https://top4top.io{path}")),
        "youjizz.com" if path.starts_with("/videos/embed/") => {
            Some(format!("https://www.youjizz.com/videos/x-{fid}.html"))
        }
        "softpedia.com" if rx!(r"(?-i)^/progDownload/.*-Download-[0-9]+\.html$").is_match(path) => {
            Some(format!(
                "https://www.softpedia.com/get/Programming/{fid}.shtml"
            ))
        }
        "pixabay.com" if path.contains("/images/download/") => {
            Some(format!("https://pixabay.com/dummy-{fid}"))
        }
        _ => None,
    };
    if let Some(new) = replacement {
        url = Url::parse(&new).map_err(|_| Error::InvalidUrl)?;
    }
    let key = match site {
        "seedr.cc" | "softpedia.com" | "youjizz.com" | "app.frame.io" | "worldclips.ru" => {
            url.to_string()
        }
        _ => format!("{site}://{fid}"),
    };
    Ok(Link {
        site,
        url,
        key,
        fid,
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
