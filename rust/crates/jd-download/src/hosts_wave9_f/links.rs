use super::{Error, Url, first, on_domain, rx, validate};
pub const ALL_DOMAINS: &[&str] = &[
    "21members.com",
    "x.com",
    "twitter.com",
    "twimg.com",
    "udemy.com",
    "pornsteep.com",
    "vidxporn.com",
    "up2img.com",
    "vk.ru",
    "vk.com",
    "vkontakte.com",
    "vkontakte.ru",
    "vkvideo.ru",
    "userapi.com",
    "vk.me",
    "vkuservideo.net",
    "vkuseraudio.net",
    "pornxs.com",
    "videowood.tv",
    "mtv.com",
    "vsco.co",
    "wesendit.com",
    "w-si.link",
    "worldstarhiphop.com",
    "worldstar.com",
    "x-art.com",
    "xchina.co",
    "xxxbunker.com",
    "zdf.de",
    "xhamster.com",
    "xhamster.xxx",
    "xhamster.desi",
    "xhamster.one",
    "xhamster1.desi",
    "xhamster2.desi",
    "xhamster3.desi",
    "xhamster46.desi",
    "openxh.com",
    "openxh1.com",
    "openxh2.com",
    "megaxh.com",
    "xhvid.com",
    "xhbranch5.com",
    "xhamster.tv",
    "airportxh.life",
    "xhsay.life",
    "xhaccess.com",
    "xhopen.com",
    "zbnu.live",
    "faphouse.com",
    "faphouse2.com",
    "ter.onl",
];
fn primary(d: &'static str) -> &'static str {
    match d {
        "twitter.com" | "twimg.com" => "x.com",
        "vk.com" | "vkontakte.ru" | "vkontakte.com" | "vkvideo.ru" | "userapi.com" | "vk.me"
        | "vkuservideo.net" | "vkuseraudio.net" => "vk.ru",
        "w-si.link" => "wesendit.com",
        "worldstar.com" => "worldstarhiphop.com",
        "xhamster.com" | "xhamster.xxx" | "xhamster.desi" | "xhamster.one" | "xhamster1.desi"
        | "xhamster2.desi" | "xhamster3.desi" | "xhamster46.desi" | "openxh.com"
        | "openxh1.com" | "openxh2.com" | "megaxh.com" | "xhvid.com" | "xhbranch5.com"
        | "xhamster.tv" | "airportxh.life" | "xhsay.life" | "xhaccess.com" | "xhopen.com"
        | "zbnu.live" | "faphouse.com" | "faphouse2.com" | "ter.onl" => "xhamster.com",
        _ => d,
    }
}
pub(super) fn allowed(site: &str, h: &str) -> bool {
    ALL_DOMAINS
        .iter()
        .any(|d| primary(d) == site && on_domain(h, d))
        || match site {
            "xhamster.com" => ["xhcdn.com", "xh.video"].iter().any(|d| on_domain(h, d)),
            "worldstarhiphop.com" => on_domain(h, "hwcdn.net"),
            "mtv.com" => on_domain(h, "mtvnservices.com"),
            "zdf.de" => on_domain(h, "zdfvodnone-vh.akamaihd.net"),
            _ => false,
        }
}
pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub key: String,
    pub fid: String,
}
fn excluded(path: &str) -> bool {
    rx!(r"^/(?:terms-of-service|contact-us|privacy-policy|search|javascript|tos|flash|footer|display|videoList|embedcode_|categories|newest|toprated|mostviewed|pornstars|forgotpassword|ourfavorites|signup|contactus|community|tags)").is_match(path)
}
fn identify<'a>(site: &str, u: &'a Url) -> Option<&'a str> {
    let q = &u[url::Position::BeforePath..url::Position::AfterQuery];
    let h = u.host_str()?;
    let re = match site {
        "21members.com" => rx!(r"^/dummy/file/(\d+)$"),
        "x.com" if on_domain(h, "twimg.com") => rx!(
            r"^/(?:media|prod/.+/vmap|amplify_video/vmap|v|ext_tw_video/.+/vid/.*|amplify_video/.+/vid/.*)/([^/]+)$"
        ),
        "x.com" => rx!(r"^/(?:i/videos/tweet/|[^/]+/status/)(\d+)(?:/video/\d+)?$"),
        "udemy.com" => {
            return first(rx!(r"^/lecture_id/(\d+)$"), u.path())
                .or_else(|| first(rx!(r"^/(.+)\?dtcode=[a-z0-9]+$"), q));
        }
        "pornsteep.com" | "vidxporn.com" => rx!(r"^/video/[a-z0-9-]+-(\d+)\.html$"),
        "up2img.com" => {
            rx!(r"^/album/[a-z0-9]{6,}/[\w-]+/viewimage/[^/]+/([^/]+)/[^/]+/[^/]+\.html$")
        }
        "vk.ru" if rx!(r"^[cp]s[a-z0-9-]+\.").is_match(h) => {
            rx!(r"^/(?:.*/)?([^/]+\.(?:mp[34]|rar|zip|pdf|[rz]\d\d))$")
        }
        "vk.ru" if u.path().starts_with("/s/") => rx!(r"^/s/v1/doc/([a-z0-9_-]+)$"),
        "vk.ru" => rx!(r"^/(?:doc|video|photo|audio)(-?\d+_-?\d+)$"),
        "pornxs.com" => rx!(r"^/(?:.*/)?(\d+)(?:-[^/]+\.html)?$"),
        "videowood.tv" => rx!(r"^/(?:embed|video)/([a-z0-9]+)$"),
        "mtv.com" => rx!(r"^/(mgid:[a-z0-9_.:-]+)$"),
        "vsco.co" if rx!(r"^/(?:.*/)?[^/]+\.(?:jpg|jpeg|png|mp4|m3u8)$").is_match(u.path()) => {
            rx!(r"/([^/]+)$")
        }
        "vsco.co" => rx!(r"^/[\w-]+/(?:media|video)/([a-f0-9-]{24,})$"),
        "wesendit.com" => rx!(r"^/(?:dl/)?([a-z0-9]+)(?:/[a-z0-9]+)?/?$"),
        "worldstarhiphop.com" => {
            return first(rx!(r"^/video\d*\.php\?v=([a-z0-9]+)$"), q).or_else(|| {
                first(
                    rx!(r"^/(?:videos|embed|featured)/([a-z0-9]+)(?:/[a-z0-9-]+)?$"),
                    u.path(),
                )
            });
        }
        "x-art.com" => rx!(r"^/((?:members/)?(?:videos|galleries)/.+|.+\.(?:mov|mp4|wmv|zip))$"),
        "xchina.co" => rx!(r"^/video/id-([a-f0-9]+)\.html$"),
        "xhamster.com" => {
            return first(rx!(r"^/(?:x?embed\.php\?video=|embed/)([a-z0-9-]+)$"), q)
                .or_else(|| first(rx!(r"^/movies/(\d+)/[^/]+\.html$"), u.path()))
                .or_else(|| {
                    first(
                        rx!(r"^/(?:[a-z]{2}/)?(?:videos|shorts|moments)/(?:[\w-]+-)?([\w-]+)$"),
                        u.path(),
                    )
                });
        }
        "xxxbunker.com" if !excluded(u.path()) => rx!(r"^/(?:embed/|player/)?([a-z0-9_-]+)$"),
        "zdf.de" => rx!(r"^/(?:.*/)?([^/]+\.(?:mp4|webm|m3u8|mpd|xml|vtt|mp3))$"),
        _ => return None,
    };
    first(re, u.path())
}
fn corrected(raw: &str) -> Result<Url, Error> {
    let raw = raw
        .strip_prefix("decryptedmediathek://")
        .map_or_else(|| raw.to_owned(), |s| format!("https://{s}"));
    let mut u = Url::parse(&raw).map_err(|_| Error::InvalidUrl)?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err(Error::InvalidUrl);
    }
    let h = u.host_str().ok_or(Error::InvalidUrl)?;
    let mut host = h
        .replace("udemydecrypted.com", "udemy.com")
        .replace("pornxsdecrypted.com", "pornxs.com")
        .replace("x-artdecrypted.com", "x-art.com");
    if h == "viacommgid" {
        "mtv.com".clone_into(&mut host);
    }
    if h == "vkontaktedecrypted.ru" {
        "vk.ru".clone_into(&mut host);
        u.set_path(
            &u.path()
                .replace("picturelink/", "photo")
                .replace("audiolink/", "audio"),
        );
    }
    u.set_host(Some(&host)).map_err(|_| Error::InvalidUrl)?;
    u.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    if on_domain(&host, "pornxs.com")
        && let Some(id) = first(
            rx!(r"^/embed\.php\?id=(\d+)$"),
            &u[url::Position::BeforePath..],
        )
    {
        u.set_path(&format!(
            "/teen-amateur-mature-cumshot-webcams/{id}-0123456789.html"
        ));
    }
    Ok(u)
}
pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = corrected(raw)?;
    let h = url.host_str().ok_or(Error::InvalidUrl)?;
    let d = ALL_DOMAINS
        .iter()
        .copied()
        .find(|d| on_domain(h, d))
        .ok_or(Error::InvalidUrl)?;
    let site = primary(d);
    let prefix = h.strip_suffix(d).ok_or(Error::InvalidUrl)?;
    let valid = match site {
        "xhamster.com" | "xchina.co" | "x-art.com" | "vsco.co" | "zdf.de" => {
            rx!(r"^(?:[\w-]+\.)?$").is_match(prefix)
        }
        "vk.ru" => {
            matches!(prefix, "" | "www." | "new.") || rx!(r"^[cp]s[a-z0-9-]+\.$").is_match(prefix)
        }
        "x.com" if d == "twimg.com" => rx!(r"^[a-z0-9]+\.$").is_match(prefix),
        _ => matches!(prefix, "" | "www."),
    };
    if !valid {
        return Err(Error::InvalidUrl);
    }
    let mut fid = identify(site, &url).ok_or(Error::InvalidUrl)?.to_owned();
    if site == "wesendit.com" && !fid.bytes().any(|b| b.is_ascii_uppercase()) {
        return Err(Error::InvalidUrl);
    }
    if site == "up2img.com" {
        fid.push('_');
        fid.push_str(
            url.path()
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .trim_end_matches(".html"),
        );
    }
    if site == "xhamster.com" {
        if prefix == "m." || rx!(r"^/(?:x?embed\.php|embed/)").is_match(url.path()) {
            url.set_path(&format!("/videos/{fid}"));
        }
        url.set_host(Some(if d == "airportxh.life" { site } else { d }))
            .map_err(|_| Error::InvalidUrl)?;
    }
    if site == "videowood.tv" {
        url.set_path(&format!("/embed/{fid}"));
    }
    if site != "vk.ru"
        || !url
            .fragment()
            .is_some_and(|s| rx!(r"^quality=\d+p$").is_match(s))
    {
        url.set_fragment(None);
    }
    if !matches!(
        site,
        "udemy.com" | "vk.ru" | "vsco.co" | "zdf.de" | "x-art.com"
    ) && d != "twimg.com"
        && !rx!(r"\.php$").is_match(url.path())
    {
        url.set_query(None);
    }
    validate(site, &url)?;
    let key = match site {
        "vk.ru" if url.path().starts_with("/video") => {
            let quality = url
                .fragment()
                .and_then(|f| f.strip_prefix("quality="))
                .unwrap_or("noneYet");
            format!("vkontakte://{fid}_{quality}")
        }
        "vk.ru" if rx!(r"^/(?:audio|photo|doc)-?\d+_").is_match(url.path()) => {
            format!("vkontakte://{fid}")
        }
        "pornsteep.com" | "vidxporn.com" | "up2img.com" | "videowood.tv" | "xchina.co"
        | "xhamster.com" => format!("{site}://{fid}"),
        "xxxbunker.com" if url.path().matches('/').count() == 2 => format!("{site}://{fid}"),
        "vsco.co" if !fid.contains('.') => format!(
            "{site}://{}",
            url.path().replace("/media/", "/").replace("/video/", "/")
        ),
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
