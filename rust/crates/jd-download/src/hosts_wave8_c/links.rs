use super::{Error, Url, first, on_domain, rx, validate};
pub const ALL_DOMAINS: &[&str] = &[
    "filehorst.de",
    "5mod-file.ru",
    "poopeegirls.com",
    "xpornium.net",
    "fuqer.com",
    "moviefap.com",
    "pstream.net",
    "freefuckvidz.com",
    "gloria.tv",
    "gloriadecrypted.tv",
    "trainbit.com",
    "webmshare.com",
    "ancensored.com",
    "espafiles.com",
    "bajafiles.com",
    "pornziz.com",
    "xnhub.com",
    "my-files.su",
    "my-files.ru",
    "fembed.com",
    "fembed.net",
    "there.to",
    "gcloud.live",
    "plycdn.xyz",
    "hlsmp4.com",
    "svpri.xyz",
    "asianclub.nl",
    "asianclub.tv",
    "javcl.me",
    "javjav.top",
    "feurl.com",
    "zidiplay.com",
    "embed.media",
    "javideo.pw",
    "playvideo.best",
    "ffem.club",
    "dunbed.xyz",
    "embed.casa",
    "sexhd.co",
    "fileone.tv",
    "luxubu.review",
    "anime789.com",
    "femax20.com",
    "smartshare.tv",
    "cercafilm.net",
    "watchjavnow.xyz",
    "layarkacaxxi.icu",
    "mycloudzz.com",
    "purefiles.in",
    "rapidplay.org",
    "2tazhfx9vrx4jnvaxt87sknw5eqbd6as.club",
    "av-th.info",
    "embedsito.com",
    "vanfem.com",
    "watch-jav-english.live",
    "dutrag.com",
    "nekolink.site",
    "pornhole.club",
    "javip.pro",
    "javlove.club",
    "javguru.tk",
    "diasfem.com",
    "cloudrls.com",
    "embedaio.com",
    "fakyutube.com",
    "javhdfree.icu",
    "fembed-hd.com",
    "suzihaza.com",
    "mambast.tk",
    "javpoll.com",
    "fembed9hd.com",
    "faurl.ga",
    "i18n.pw",
    "zojav.com",
    "imfb.xyz",
    "javenglish.me",
];
pub(super) fn is_fembed(site: &str) -> bool {
    ALL_DOMAINS
        .iter()
        .skip_while(|s| **s != "fembed.com")
        .any(|s| *s == site)
}
pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub fid: String,
    pub key: String,
}
pub(super) fn allowed(site: &str, h: &str) -> bool {
    on_domain(h, site)
        || match site {
            "pornziz.com" => on_domain(h, "xnhub.com"),
            "my-files.su" => on_domain(h, "my-files.ru"),
            "espafiles.com" => on_domain(h, "bajafiles.com"),
            _ => false,
        }
}
fn identity<'a>(site: &str, u: &'a Url) -> Option<&'a str> {
    let full = &u[url::Position::BeforePath..url::Position::AfterQuery];
    let re = match site {
        "filehorst.de" => return first(rx!(r"^/(?:d/|download\.php\?file=)([a-z0-9]+)$"), full),
        "5mod-file.ru" => rx!(r"^/download/file/([0-9]+)\.php$"),
        "poopeegirls.com" => rx!(r"^/v-[0-9]+-([a-z0-9-]+)\.html$"),
        "xpornium.net" => rx!(r"^/(?:watch|embed)/([a-z0-9]+)$"),
        "fuqer.com" => {
            return first(rx!(r"^/(?:videos/[a-z0-9-]+-([0-9]+)\.html)$"), full)
                .or_else(|| first(rx!(r"^/nuevo/player/embed\.php\?key=([0-9]+)$"), full));
        }
        "moviefap.com" => {
            return first(rx!(r"^/videos/[a-z0-9]+/([a-z0-9_-]+)\.html$"), full).or_else(|| {
                first(
                    rx!(r"^/embedding_player/embedding_feed\.php\?viewkey=([a-z0-9]+)$"),
                    full,
                )
            });
        }
        "pstream.net" => rx!(r"^/(?:e|v)/([a-z0-9]+)$"),
        "freefuckvidz.com" => rx!(r"^/free-porn/([0-9]+)$"),
        "gloria.tv" => rx!(r"^/([0-9]+)$"),
        "trainbit.com" => rx!(r"^/files/([0-9]+)/[^/]+$"),
        "webmshare.com" | "my-files.su" => rx!(r"^/([a-z0-9]+)$"),
        "ancensored.com" => rx!(r"^/clip/[a-z0-9-]+/[a-z0-9-]+/([a-f0-9]{24})$"),
        "espafiles.com" => rx!(r"^/f/([a-z0-9_-]+)$"),
        "xnhub.com" if u.path().starts_with("/embed/") => rx!(r"^/embed/([0-9]+)$"),
        "pornziz.com" | "xnhub.com" => rx!(r"^/video/[a-z0-9-]+-([0-9]+)\.html$"),
        _ => rx!(r"^/(?:v|f)/([a-z0-9_-]+)$"),
    };
    first(re, u.path())
}
pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let (scheme, rest) = raw.split_once("://").ok_or(Error::InvalidUrl)?;
    let pseudo = scheme.eq_ignore_ascii_case("decryptedforFEmbedHosterPlugin");
    let mut url = Url::parse(&format!("https://{rest}")).map_err(|_| Error::InvalidUrl)?;
    if !pseudo && !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https") {
        return Err(Error::InvalidUrl);
    }
    let h = url.host_str().ok_or(Error::InvalidUrl)?;
    let bare = h.strip_prefix("www.").unwrap_or(h);
    let site = match bare {
        "gloriadecrypted.tv" if h == bare && scheme == "http" => "gloria.tv",
        "gloria.tv" | "gloriadecrypted.tv" => return Err(Error::InvalidUrl),
        "bajafiles.com" => "espafiles.com",
        "my-files.ru" => "my-files.su",
        _ => ALL_DOMAINS
            .iter()
            .copied()
            .find(|s| *s == bare)
            .ok_or(Error::InvalidUrl)?,
    };
    let fid = identity(site, &url).ok_or(Error::InvalidUrl)?.to_owned();
    let fembed = is_fembed(site);
    if pseudo && !fembed {
        return Err(Error::InvalidUrl);
    }
    validate(if site == "gloria.tv" { bare } else { site }, &url)?;
    if !fembed {
        url.set_fragment(None);
    }
    match site {
        "filehorst.de" => {
            url.set_path("/download.php");
            url.set_query(Some(&format!("file={fid}")));
        }
        "xpornium.net" | "pstream.net" => {
            let prefix = if site == "pstream.net" {
                "www.pstream.net/e"
            } else {
                "xpornium.net/watch"
            };
            url = Url::parse(&format!("https://{prefix}/{fid}")).map_err(|_| Error::InvalidUrl)?;
        }
        "my-files.su" | "espafiles.com" => {
            url.set_host(Some(site)).map_err(|_| Error::InvalidUrl)?;
        }
        "gloria.tv" => url.set_scheme("http").map_err(|()| Error::InvalidUrl)?,
        _ => {}
    }
    let key = match site {
        "poopeegirls.com" | "moviefap.com" | "gloria.tv" => url.to_string(),
        _ if fembed => {
            let label = first(
                rx!(r"^label=([0-9]+p)$"),
                url.fragment().unwrap_or_default(),
            )
            .ok_or(Error::InvalidUrl)?;
            format!("{site}://{fid}/{label}/null")
        }
        _ => format!("{site}://{fid}"),
    };
    Ok(Link {
        site,
        url,
        fid,
        key,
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
