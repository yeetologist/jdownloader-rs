use super::{Error, Url, first, on_domain, rx, validate};

pub const ALL_DOMAINS: &[&str] = &[
    "chomikuj.pl",
    "ctfile.com",
    "ctdisk.com",
    "400gb.com",
    "pipipan.com",
    "t00y.com",
    "bego.cc",
    "72k.us",
    "tc5.us",
    "545c.com",
    "sn9.us",
    "089u.com",
    "u062.com",
    "474b.com",
    "590m.com",
    "n802.com",
    "cum.st",
    "cyberdrop.cr",
    "cyberdrop.me",
    "cyberdrop.to",
    "cyberdrop.cc",
    "cyberdrop.ch",
    "czechav.com",
    "8tracks.com",
    "facebook.com",
    "fastdownloader.42web.io",
    "fileconvoy.com",
    "freeviewmovies.com",
    "funimation.com",
    "dlvr1.net",
    "cloudfront.net",
    "gopro.com",
    "workers.dev",
    "workers.cloudflare.com",
    "cdn.web-dl.eu.org",
    "hentaidude.com",
    "hentai-foundry.com",
    "imagefap.com",
    "imagenetz.de",
    "imageshack.com",
    "imageshack.us",
];

fn primary(d: &'static str) -> &'static str {
    match d {
        "ctdisk.com" | "400gb.com" | "pipipan.com" | "t00y.com" | "bego.cc" | "72k.us"
        | "tc5.us" | "545c.com" | "sn9.us" | "089u.com" | "u062.com" | "474b.com" | "590m.com"
        | "n802.com" => "ctfile.com",
        "cyberdrop.me" | "cyberdrop.to" | "cyberdrop.cc" | "cyberdrop.ch" => "cyberdrop.cr",
        "dlvr1.net" | "cloudfront.net" => "funimation.com",
        "workers.cloudflare.com" => "workers.dev",
        "imageshack.us" => "imageshack.com",
        _ => d,
    }
}
pub(super) fn allowed(site: &str, h: &str) -> bool {
    ALL_DOMAINS
        .iter()
        .any(|d| primary(d) == site && on_domain(h, d))
        || match site {
            "facebook.com" => on_domain(h, "fbcdn.net") || on_domain(h, "fbsbx.com"),
            "imageshack.com" => on_domain(h, "imageshack.net"),
            "imagefap.com" => on_domain(h, "imagefapusercontent.com") || on_domain(h, "fap.to"),
            "gopro.com" => {
                on_domain(h, "goprocloud.com") || on_domain(h, "gopro-media.s3.amazonaws.com")
            }
            _ => false,
        }
}
pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub key: String,
    pub fid: String,
}
fn host(h: &str) -> Option<&'static str> {
    let d = ALL_DOMAINS.iter().copied().find(|d| on_domain(h, d))?;
    let site = primary(d);
    let pre = h.strip_suffix(d)?;
    let ok = match site {
        "ctfile.com" => rx!(r"^(?:[a-z0-9]+\.)?$").is_match(pre),
        "funimation.com" => d != site && rx!(r"^[a-z0-9_]+\.$").is_match(pre),
        "workers.dev" => !pre.is_empty(),
        "cyberdrop.cr" => rx!(r"^(?:www\.|fs-?[0-9]+\.)?$").is_match(pre),
        "cum.st" => matches!(pre, "" | "www." | "cdn."),
        "facebook.com" => matches!(pre, "" | "www." | "m." | "web."),
        "fastdownloader.42web.io" | "gopro.com" | "cdn.web-dl.eu.org" => pre.is_empty(),
        "hentai-foundry.com" => pre == "www.",
        _ => matches!(pre, "" | "www."),
    };
    ok.then_some(site)
}
fn identify<'a>(site: &str, u: &'a Url) -> Option<&'a str> {
    let h = u.host_str()?;
    let q = &u[url::Position::BeforePath..url::Position::AfterQuery];
    let re = match site {
        "chomikuj.pl" => rx!(r"/[^/]*,([0-9]+)(?:\.[^/]+)?$"),
        "ctfile.com" if !u.path().starts_with("/f/") => rx!(r"^/(?:fs|file)/([0-9]+-[0-9]+)$"),
        "ctfile.com" => rx!(r"^/(?:f/([0-9]+-[0-9]+(?:-[a-f0-9]+)?|tempdir-[a-z0-9_-]+))$"),
        "cum.st" if h == "cdn.cum.st" => rx!(r"^/media/(.+/[^/]+)$"),
        "cum.st" => rx!(r"^/creators/[^/]+/[0-9]+/((?:post/[0-9]+|dm/[a-z0-9_-]+))$"),
        "cyberdrop.cr" if h.starts_with("fs") => rx!(r"^/(.+\.(?:jpeg|webp|tiff|[a-z0-9]{3}))$"),
        "cyberdrop.cr" => rx!(r"^/(?:e|f)/([a-z0-9]+)$"),
        "czechav.com" => rx!(r"^/members/(.+?)/?$"),
        "8tracks.com" => rx!(r"^/([a-z0-9_-]+/[a-z0-9_-]+)/?$"),
        "facebook.com"
            if u.path().starts_with("/watch")
                || matches!(u.path(), "/video.php" | "/photo.php" | "/photo/") =>
        {
            let field = if u.path().starts_with("/photo") {
                "fbid"
            } else {
                "v"
            };
            if !matches!(
                u.path(),
                "/watch" | "/watch/" | "/watch/live/" | "/video.php" | "/photo.php" | "/photo/"
            ) {
                return None;
            }
            return u.query()?.split('&').find_map(|p| {
                let (key, v) = p.split_once('=')?;
                (key == field && rx!(r"^[0-9]+$").is_match(v)).then_some(v)
            });
        }
        "facebook.com" => rx!(r"^/[^/]+/(?:videos|photos/a\.[0-9]+)/([0-9]+)/?$"),
        "fastdownloader.42web.io" => {
            return first(rx!(r"^/download\.php\?h=[a-f0-9]+/([^/?&]+)$"), q);
        }
        "fileconvoy.com" => return first(rx!(r"^/gf\.php\?id=([^/&]+)(?:&.*)?$"), q),
        "freeviewmovies.com" if u.path().starts_with("/embed/") => rx!(r"^/embed/([0-9]+)/?$"),
        "freeviewmovies.com" => rx!(r"^/videos?/([0-9]+)/[a-z0-9-]+/?$"),
        "funimation.com" => {
            rx!(r"^/FunimationStoreFront/[0-9]+/(?:English|Japanese)/(?:.*/)?([^/]+)$")
        }
        "gopro.com" => rx!(r"^/download(?:premium|free)/([^/]+/[^/]+(?:/[^/]+)?)$"),
        "workers.dev" | "cdn.web-dl.eu.org" => rx!(r"/([^/]+)$"),
        "hentaidude.com" => rx!(r"/([^/]*(?:-episode-[0-9]+|ova))/$"),
        "hentai-foundry.com" if u.path().starts_with("/stories/") => {
            rx!(r"^/stories/user/[a-z0-9_-]+/([0-9]+)/[a-z0-9_-]+\.pdf$")
        }
        "hentai-foundry.com" => rx!(r"^/pictures/user/[a-z0-9_-]+/([0-9]+)(?:/[a-z0-9_-]+)?$"),
        "imagefap.com" if u.path() == "/video.php" => {
            return first(rx!(r"^/video\.php\?vid=([0-9]+)(?:&.*)?$"), q);
        }
        "imagefap.com" => rx!(r"^/photo/([0-9]+)(?:/.*)?$"),
        "imagenetz.de" if u.path() == "/vor-download.php" => {
            return first(rx!(r"^/(vor-download\.php\?shortkey=[a-z0-9]+)$"), q);
        }
        "imagenetz.de" => rx!(r"^/(download/[a-f0-9]{32}\.html|[a-z0-9]+)$"),
        "imageshack.com" => rx!(r"^/[if]/([a-z0-9]+)$"),
        _ => return None,
    };
    first(re, u.path())
}
fn key(site: &str, url: &Url, id: &str) -> String {
    match site {
        "ctfile.com" => {
            let mut parts = id.split('-');
            match (parts.next(), parts.next()) {
                (Some(user), Some(file)) if user != "tempdir" => {
                    format!("{site}:///user/{user}/file/{file}")
                }
                _ => url.to_string(),
            }
        }
        "cyberdrop.cr" => format!("cyberdrop://{}", url.path().trim_start_matches('/')),
        "cum.st" if url.host_str() == Some("cdn.cum.st") => {
            first(rx!(r"/([a-f0-9]{64})(?:/|$)"), url.path()).map_or_else(
                || format!("cumst://path/{}", url.path()),
                |hash| format!("cumst://filehash_sha256/{hash}"),
            )
        }
        "facebook.com" => format!(
            "{site}://{id}/{}",
            if url.path().contains("photo") {
                "photo"
            } else {
                "video"
            }
        ),
        "imageshack.com" => format!("imageshackcom://image/{id}"),
        "chomikuj.pl" | "fileconvoy.com" | "freeviewmovies.com" | "gopro.com"
        | "hentai-foundry.com" | "imagefap.com" | "imagenetz.de" => format!("{site}://{id}"),
        _ => url.to_string(),
    }
}
pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    let h = url.host_str().ok_or(Error::InvalidUrl)?;
    let site = host(h).ok_or(Error::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Error::InvalidUrl);
    }
    let fid = identify(site, &url).ok_or(Error::InvalidUrl)?.to_owned();
    let corrected = match site {
        "cyberdrop.cr" => format!("{}.cr", h.rsplit_once('.').ok_or(Error::InvalidUrl)?.0),
        "imageshack.com" => h.replace("imageshack.us", "imageshack.com"),
        _ => h.to_owned(),
    };
    url.set_host(Some(&corrected))
        .map_err(|_| Error::InvalidUrl)?;
    url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    url.set_fragment(None);
    match site {
        "imagefap.com" if url.path() == "/video.php" => url.set_query(Some(&format!("vid={fid}"))),
        "imagefap.com" => {
            url.set_path(&format!("/photo/{fid}/"));
            url.set_query(None);
        }
        "facebook.com"
            if url.query().is_some() && matches!(url.path(), "/photo.php" | "/photo/") =>
        {
            url.set_query(Some(&format!("fbid={fid}")));
        }
        "facebook.com" if url.path().starts_with("/watch") || url.path() == "/video.php" => {
            url.set_query(Some(&format!("v={fid}")));
        }
        "fastdownloader.42web.io"
        | "fileconvoy.com"
        | "workers.dev"
        | "cdn.web-dl.eu.org"
        | "funimation.com"
        | "ctfile.com"
        | "cum.st"
        | "cyberdrop.cr" => {}
        "imagenetz.de" if url.path() == "/vor-download.php" => {}
        _ => url.set_query(None),
    }
    validate(site, &url)?;
    let key = key(site, &url, &fid);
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
