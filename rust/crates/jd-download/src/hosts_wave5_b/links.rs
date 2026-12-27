use super::{Error, Url, first, on_domain, rx, validate};
pub const ALL_DOMAINS: &[&str] = &[
    "primeplus.pro",
    "tropicshare.com",
    "yourporntube.com",
    "tokyvideo.com",
    "yapfiles.ru",
    "yapfiles.com",
    "fileskachat.com",
    "xiaoshenke.net",
    "peekvids.com",
    "model-kartei.de",
    "vine.co",
    "recordbate.com",
    "filedo.net",
    "grabitshare.com",
    "cloudgenic.net",
    "opendrive.com",
    "od.lk",
    "bato.to",
    "battwo.com",
    "batotoo.com",
    "dto.to",
    "hto.to",
    "mangatoto.to",
    "mto.to",
    "wto.to",
    "comiko.net",
    "batocomic.com",
    "batocomic.net",
    "batocomic.org",
    "comiko.org",
    "mangatoto.com",
    "mangatoto.net",
    "mangatoto.org",
    "readtoto.com",
    "readtoto.net",
    "readtoto.org",
    "xbato.com",
    "xbato.net",
    "xbato.org",
    "zbato.com",
    "zbato.net",
    "zbato.org",
    "ato.to",
    "bato.ac",
    "bato.bz",
    "bato.cc",
    "bato.cx",
    "bato.day",
    "bato.id",
    "bato.pw",
    "bato.red",
    "bato.run",
    "bato.sh",
    "bato.vc",
    "batoto.in",
    "batoto.tv",
    "batotwo.com",
    "batpub.com",
    "batread.com",
    "jto.to",
    "kuku.to",
    "lto.to",
    "nto.to",
    "okok.to",
    "ruru.to",
    "vba.to",
    "vto.to",
    "wba.to",
    "xba.to",
    "xdxd.to",
    "xto.to",
    "yba.to",
    "yto.to",
    "zba.to",
];
fn primary(domain: &str) -> Option<&'static str> {
    let d = ALL_DOMAINS.iter().copied().find(|d| *d == domain)?;
    Some(match d {
        "od.lk" => "opendrive.com",
        "yapfiles.com" => "yapfiles.ru",
        _ if ALL_DOMAINS
            .iter()
            .skip_while(|d| **d != "bato.to")
            .any(|x| *x == d) =>
        {
            "bato.to"
        }
        _ => d,
    })
}
pub(super) fn allowed(site: &str, h: &str) -> bool {
    ALL_DOMAINS
        .iter()
        .any(|d| on_domain(h, d) && primary(d) == Some(site))
        || match site {
            "bato.to" => on_domain(h, "batoto.net"),
            "vine.co" => on_domain(h, "vineapp.com") || on_domain(h, "twimg.com"),
            "tokyvideo.com" => on_domain(h, "tokyvideo.net"),
            _ => false,
        }
}
pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub key: String,
    pub fid: String,
}

fn identify(site: &str, u: &Url) -> Option<String> {
    let p = u.path();
    let q = &u[url::Position::BeforePath..url::Position::AfterQuery];
    let re = match site {
        "primeplus.pro" => rx!(r"^/file/([a-f0-9]{13})(?:/[^/]*)?$"),
        "tropicshare.com" => rx!(r"^/files/([0-9]+)$"),
        "bato.to" => {
            let c = rx!(r"^/areader\?id=([a-z0-9]+)&p=([0-9]+)$").captures(q)?;
            return Some(format!("{}_{}", c.get(1)?.as_str(), c.get(2)?.as_str()));
        }
        "yourporntube.com" => {
            return first(rx!(r"^/video/([0-9]+)(?:/[a-z0-9-]+/?)?$"), p)
                .or_else(|| first(rx!(r"^/embed/([a-f0-9]{20})$"), p))
                .map(str::to_owned);
        }
        "tokyvideo.com" => {
            return first(rx!(r"^/video/([a-z0-9_-]+)$"), p)
                .or_else(|| first(rx!(r"^/embed/([0-9]+)$"), p))
                .map(str::to_owned);
        }
        "yapfiles.ru" => rx!(r"^/(?:show|files)/([0-9]+)/[a-f0-9]{32}\.(?:mp4|flv)(?:\.html)?$"),
        "fileskachat.com" => rx!(r"^/file/([0-9]+_[a-f0-9]{32})\.html$"),
        "xiaoshenke.net" => rx!(r"^/video[a-z]?/([a-f0-9]+)(?:/[a-z0-9_/+=%-]+)?$"),
        "peekvids.com" => {
            return first(rx!(r"^/(?:watch\?v=|v/)([a-z0-9_-]+)(?:/[a-z0-9_-]+)?$"), q)
                .map(str::to_owned);
        }
        "model-kartei.de" => {
            rx!(r"^/(?:(?:fotos|photos)/(?:foto|photo)|videos?/video)/([0-9]+)/?$")
        }
        "vine.co" => rx!(r"^/v/([a-z0-9]+)$"),
        "recordbate.com" => rx!(r"^/videos/([^/]+)$"),
        "filedo.net" => rx!(r"^/d/([a-f0-9-]{32,})"),
        "grabitshare.com" => {
            return first(rx!(r"^/(?:\?d=|download\.php\?id=)([a-z0-9]+)$"), q)
                .or_else(|| first(rx!(r"^/(?:[a-z]{2}/)?file/([0-9]+)/$"), p))
                .map(str::to_owned);
        }
        "cloudgenic.net" => rx!(r"^/file/([a-f0-9]{32})(?:/[^/]+)?$"),
        "opendrive.com" => {
            return if on_domain(u.host_str()?, "od.lk") {
                first(rx!(r"^/[df]/([a-z0-9_-]+)$"), q)
            } else {
                first(rx!(r"^/files\?([a-z0-9_-]+)$"), q)
            }
            .map(str::to_owned);
        }
        _ => return None,
    };
    first(re, p).map(str::to_owned)
}

pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Error::InvalidUrl);
    }
    url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    url.set_fragment(None);
    let h = url.host_str().ok_or(Error::InvalidUrl)?;
    let domain = h.strip_prefix("www.").unwrap_or(h);
    let site = if rx!(r"^(?:[a-z0-9]+\.)?(?:opendrive\.com|od\.lk)$").is_match(domain) {
        "opendrive.com"
    } else {
        primary(domain).ok_or(Error::InvalidUrl)?
    };
    validate(site, &url)?;
    let fid = identify(site, &url).ok_or(Error::InvalidUrl)?;
    match site {
        "opendrive.com" => {
            url = Url::parse(&format!("https://od.lk/f/{fid}")).map_err(|_| Error::InvalidUrl)?;
        }
        "yapfiles.ru" => {
            let file = url
                .path()
                .rsplit('/')
                .next()
                .ok_or(Error::InvalidUrl)?
                .trim_end_matches(".html");
            url = Url::parse(&format!("https://www.yapfiles.ru/show/{fid}/{file}.html"))
                .map_err(|_| Error::InvalidUrl)?;
        }
        "bato.to" | "peekvids.com" | "grabitshare.com" | "filedo.net" => {}
        _ => url.set_query(None),
    }
    let key = match site {
        "bato.to" | "fileskachat.com" | "grabitshare.com" => raw.to_owned(),
        "tokyvideo.com" if url.path().starts_with("/video/") => raw.to_owned(),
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
