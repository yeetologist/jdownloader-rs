use super::{Error, Url, first, on_domain, rx, validate};

pub const ALL_DOMAINS: &[&str] = &[
    "badjojo.com",
    "volafile.org",
    "volafile.io",
    "tmz.com",
    "tookapic.com",
    "xxxaporndecrypted.com",
    "xxxaporn.com",
    "givemegay.com",
    "tubous.com",
    "videos.sapo.pt",
    "videos.sapo.cv",
    "videos.sapo.ao",
    "videos.sapo.mz",
    "videos.sapo.tl",
    "younowdecrypted.com",
    "younow.com",
    "mp4player.site",
    "streamembed.com",
    "sigmatv.com",
    "mediasetplay.mediaset.it",
    "mediasetinfinity.mediaset.it",
    "palcomix.com",
    "xbooru.com",
    "javynow.com",
    "temp.sh",
];

fn primary(d: &'static str) -> &'static str {
    match d {
        "volafile.io" => "volafile.org",
        "xxxaporndecrypted.com" => "xxxaporn.com",
        "younowdecrypted.com" => "younow.com",
        "streamembed.com" => "mp4player.site",
        "mediasetinfinity.mediaset.it" => "mediasetplay.mediaset.it",
        d if d.starts_with("videos.sapo.") => "videos.sapo.pt",
        _ => d,
    }
}
pub(super) fn allowed(site: &str, h: &str) -> bool {
    ALL_DOMAINS
        .iter()
        .any(|d| primary(d) == site && !d.contains("decrypted") && on_domain(h, d))
        || matches!(
            (site, h),
            (
                "mediasetplay.mediaset.it",
                "feed.entertainment.tv.theplatform.eu"
            )
        )
        || site == "tmz.com" && on_domain(h, "tmzprod.com")
}
fn host(h: &str) -> Option<&'static str> {
    let d = ALL_DOMAINS.iter().copied().find(|d| on_domain(h, d))?;
    let prefix = h.strip_suffix(d)?;
    let ok = match d {
        "volafile.org" => rx!(r"^(?:www\.|dl[0-9]+\.)?$").is_match(prefix),
        "tmz.com" => matches!(prefix, "" | "www." | "m."),
        "tookapic.com" => matches!(prefix, "" | "stock."),
        "xxxaporn.com" => matches!(prefix, "" | "www." | "media." | "www.media."),
        "tubous.com" => matches!(prefix, "" | "www." | "embeds."),
        d if d.starts_with("videos.sapo.") => rx!(r"^(?:[a-z0-9_]+\.)?$").is_match(prefix),
        _ => matches!(prefix, "" | "www."),
    };
    ok.then_some(primary(d))
}
pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub key: String,
    pub fid: String,
}
fn identify<'a>(site: &str, u: &'a Url) -> Option<&'a str> {
    let h = u.host_str()?;
    let q = &u[url::Position::BeforePath..url::Position::AfterQuery];
    let re = match site {
        "badjojo.com" => rx!(r"^/([0-9]+)/.+$"),
        "volafile.org" if h.starts_with("dl") => rx!(r"^/(?:redir/)?get/([a-z0-9_-]+)/[^/]+$"),
        "volafile.org" => rx!(r"^/(?:get|download)/([a-z0-9_-]+)/[^/]+$"),
        "tmz.com" => rx!(r"^/videos/([a-z0-9_-]+)/?$"),
        "tookapic.com" => rx!(r"^/photos/([0-9]+)/?$"),
        "xxxaporn.com" if h.contains("media.") => rx!(r"^/video/([0-9]+)$"),
        "xxxaporn.com" => rx!(r"^/([0-9]+)/[a-z0-9_-]+\.html$"),
        "givemegay.com" => rx!(r"^/([0-9]+)/[a-z0-9-]+\.html$"),
        "tubous.com" if h.starts_with("embeds.") => rx!(r"^/embed/([0-9]+)/?$"),
        "tubous.com" => rx!(r"^/videos/([0-9]+)(?:/[a-z0-9-]+)?/?$"),
        "videos.sapo.pt" => rx!(r"^/([a-z0-9_]{20})$"),
        "younow.com" => rx!(r"^/[^/]+/([0-9]+)$"),
        "mp4player.site" => return first(rx!(r"^/watch\?v=([a-z0-9]+)(?:&.*)?$"), q),
        "sigmatv.com" => rx!(r"^/shows/[^/]+/episodes/([0-9]+)$"),
        "mediasetplay.mediaset.it" => rx!(r"^/video/[^/]+/[a-z0-9_-]+_(FD[0-9]{14})$"),
        "palcomix.com" => rx!(r"^/[^/]+/imagepages/image([0-9]+)\.html$"),
        "xbooru.com" => {
            return first(
                rx!(r"^/index\.php\?page=post&s=view&id=([0-9]+)(?:&.*)?$"),
                q,
            );
        }
        "javynow.com" if u.path().starts_with("/player/") => rx!(r"^/player/([0-9]+)/?$"),
        "javynow.com" => return first(rx!(r"^/video(?:\.php\?id=|/)([a-z0-9]+)"), q),
        "temp.sh" => rx!(r"^/([a-z0-9]+)/[^/]+$"),
        _ => return None,
    };
    first(re, u.path())
}
pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    let h = url.host_str().ok_or(Error::InvalidUrl)?;
    let site = host(h).ok_or(Error::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Error::InvalidUrl);
    }
    let fid = identify(site, &url).ok_or(Error::InvalidUrl)?.to_owned();
    let corrected = match h {
        "m.tmz.com" => "www.tmz.com".to_owned(),
        _ => h.replace("decrypted.com", ".com"),
    };
    url.set_host(Some(&corrected))
        .map_err(|_| Error::InvalidUrl)?;
    url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    url.set_fragment(None);
    match site {
        "mp4player.site" => url.set_query(Some(&format!("v={fid}"))),
        "xbooru.com" => url.set_query(Some(&format!("page=post&s=view&id={fid}"))),
        "javynow.com" if url.path() == "/video.php" => url.set_query(Some(&format!("id={fid}"))),
        _ => url.set_query(None),
    }
    validate(site, &url)?;
    let key = match site {
        "badjojo.com" if url.host_str() == Some("www.badjojo.com") => {
            "badjojo.com://www.".to_owned()
        }
        "tmz.com" | "mp4player.site" | "mediasetplay.mediaset.it" | "javynow.com" | "temp.sh" => {
            format!("{site}://{fid}")
        }
        _ => url.to_string(),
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
