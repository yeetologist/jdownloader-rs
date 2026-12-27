use super::{Error, Url, first, on_domain, rx};

macro_rules! sites {
    ($($main:literal $(| $alias:literal)*),+ $(,)?) => {
        pub const ALL_DOMAINS: &[&str] = &[$($main, $($alias,)*)+];
        pub(super) fn pages(site: &str) -> fn(&str) -> bool {
            match site {
                $($main => |h| belongs($main,h),)+
                _ => |_| false,
            }
        }
        fn primary(host: &str) -> Option<&'static str> {
            match host {
                $($main $(| $alias)* => Some($main),)+
                _=>None
            }
        }
    }
}
sites! {
    "ok.ru",
    "otr-files.de",
    "axfc.net",
    "hog.tv" | "hog.mobi",
    "sexu.com" | "sexu.site",
    "116pan.xyz" | "116pan.com",
    "giphy.com",
    "emload.com" | "emload.al" | "wdupload.com",
    "hotpic.cc" | "hotpic.me",
    "moguwp.com",
    "toplik.pl",
    "vids.myspace.com" | "myspace.com" | "mediaservices.myspace.com",
    "filmexnxx.net" | "bluevideos.net",
    "pornoxnxx.video" | "videospornograficos.net",
    "rubias19.red",
    "redporn.video",
    "voglioporno.gratis" | "vogliosesso.org",
    "xnxxvideos.gratis" | "pretoporno.com",
    "xxxbucetas.net",
    "open3dlab.com",
    "smutba.se",
    "sfmlab.com",
    "upfiles.com" | "upfiles.app" | "upfiles.io" | "upfiles.download" | "upfilesurls.com" | "nexnoo.com" | "upfion.com" | "upfilesgo.com",
    "goonbox.cr" | "jpg6.su" | "jpg7.cr" | "jpg5.su" | "jpg4.su" | "jpg3.su" | "jpg2.su" | "jpg1.su" | "jpeg.pet" | "jpg.pet" | "jpg.fishing" | "jpg.fish" | "jpg.church",
    "putmega.com",
}

pub(super) fn belongs(site: &str, h: &str) -> bool {
    ALL_DOMAINS
        .iter()
        .any(|d| primary(d) == Some(site) && on_domain(h, d))
        || site == "putmega.com" && on_domain(h, "goonbox.cr")
}

pub(super) fn media(site: &str, h: &str) -> bool {
    belongs(site, h)
        || match site {
            "ok.ru" => on_domain(h, "okcdn.ru") || on_domain(h, "mycdn.me"),
            "otr-files.de" => on_domain(h, "otr-files.net"),
            "vids.myspace.com" => on_domain(h, "myspacecdn.com"),
            "smutba.se" | "sfmlab.com" => on_domain(h, "open3dlab.com"),
            _ => false,
        }
}

pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub fid: String,
    pub id: String,
    pub key: Option<String>,
    pub original: Url,
}

fn input_host(raw: &str) -> Option<&'static str> {
    if let Some(site) = primary(raw) {
        return Some(site);
    }
    let (prefix, base) = raw.split_once('.')?;
    let site = primary(base)?;
    let valid = match site {
        "ok.ru" => rx!(r"^[a-z0-9]+$").is_match(prefix),
        "axfc.net" => rx!(r"^www[0-9]*$").is_match(prefix),
        "giphy.com" => rx!(r"^(www|media[0-9]*)$").is_match(prefix),
        "filmexnxx.net" | "pornoxnxx.video" | "rubias19.red" | "redporn.video"
        | "voglioporno.gratis" | "xnxxvideos.gratis" | "xxxbucetas.net" => {
            rx!(r"^[a-z0-9_]+$").is_match(prefix)
        }
        _ => prefix == "www",
    };
    valid.then_some(site)
}

fn file_id<'a>(site: &str, url: &'a Url) -> Option<&'a str> {
    let path = url.path();
    let pattern = match site {
        "ok.ru" => {
            rx!(r"^/(?:video|videoembed|web-api/video/moviePlayer|live)/([0-9]+(?:-[0-9]+)?)$")
        }
        "otr-files.de" => {
            return first(
                rx!(
                    r#"^/(?:\?file=|index\.php\?option=com_content&task=view&id=[0-9]+&Itemid=[0-9]+&server=[0-9]+&f=)([^<>"']+\.(?:otrkey|otr2))$"#
                ),
                &url[url::Position::BeforePath..url::Position::AfterQuery],
            );
        }
        "axfc.net" => rx!(r"^/(?:u|uploader/[^/]+/so)/([0-9]+)[^/]*$"),
        "hog.tv" => rx!(r"^/video/([0-9]+)_[a-z0-9_-]+$"),
        "sexu.com" => rx!(r"^/([0-9]+)/$"),
        "116pan.xyz" => rx!(r"^/f/([a-z0-9]{6,})$"),
        "giphy.com" => rx!(r"^/(?:gifs/(?:[a-z0-9-]+-)?|media/)([a-z0-9]+)$"),
        "emload.com" => rx!(r"^/(?:v2/)?file/([a-z0-9_-]+)(?:/[^/]+)?$"),
        "hotpic.cc" => rx!(r"^/i/([a-z0-9]+)$"),
        "moguwp.com" => rx!(r"^/file/([a-z0-9-]+)$"),
        "toplik.pl" => rx!(r"^/([a-f0-9]{8})(?:/[^/]+)?$"),
        "vids.myspace.com" => match url.host_str()?.trim_start_matches("www.") {
            "myspace.com" => rx!(r"^/(?:[a-z0-9_.-]+/)?video/[a-z0-9_-]+/([0-9]+)$"),
            "mediaservices.myspace.com" => rx!(r"^/services/media/embed\.aspx/m=([0-9]+)$"),
            _ => return None,
        },
        "open3dlab.com" | "smutba.se" | "sfmlab.com" => {
            rx!(r"^/project/mirror/download/([a-f0-9-]+)/?$")
        }
        "upfiles.com" => rx!(r"^/([a-z0-9]{2,})$"),
        "goonbox.cr" | "putmega.com" => rx!(r"^/(?:img|image|video)/([a-z0-9.%-]+)$"),
        _ => rx!(r"^/(.+)\.html$"),
    };
    first(pattern, path)
}

pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let original = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    if !matches!(original.scheme(), "http" | "https")
        || original.port().is_some()
        || !original.username().is_empty()
        || original.password().is_some()
    {
        return Err(Error::InvalidUrl);
    }
    let host = original.host_str().ok_or(Error::InvalidUrl)?;
    let site = input_host(host).ok_or(Error::InvalidUrl)?;
    let fid = file_id(site, &original)
        .ok_or(Error::InvalidUrl)?
        .to_owned();
    let mut url = original.clone();
    url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    url.set_fragment(None);
    if site != "otr-files.de" {
        url.set_query(None);
    }
    let mut key = None;
    let domain = host.trim_start_matches("www.");
    match site {
        "ok.ru" => {
            url =
                Url::parse(&format!("https://ok.ru/video/{fid}")).map_err(|_| Error::InvalidUrl)?;
        }
        "vids.myspace.com" if domain == "mediaservices.myspace.com" => {
            url = Url::parse(&format!("https://myspace.com/video/{fid}"))
                .map_err(|_| Error::InvalidUrl)?;
        }
        "axfc.net" => {
            let normalized = if original.query().is_none() {
                raw.replacen('&', "?", 1)
            } else {
                raw.to_owned()
            };
            key = Url::parse(&normalized).ok().and_then(|v| {
                v.query_pairs()
                    .find(|(k, _)| k == "key")
                    .map(|(_, v)| v.into_owned())
            });
            if let Some((path, _)) = original.path().split_once('&') {
                url.set_path(path);
            }
        }
        "giphy.com" if original.path().starts_with("/media/") => {
            url = Url::parse(&format!("https://giphy.com/gifs/{fid}"))
                .map_err(|_| Error::InvalidUrl)?;
        }
        "upfiles.com" => {
            let target = match domain {
                "upfiles.app" | "upfiles.io" | "upfilesurls.com" => site,
                _ => domain,
            };
            url.set_host(Some(target)).map_err(|_| Error::InvalidUrl)?;
        }
        "goonbox.cr"
            if matches!(
                domain,
                "jpg.church"
                    | "jpg.fish"
                    | "jpg.fishing"
                    | "jpg.pet"
                    | "jpeg.pet"
                    | "jpg1.su"
                    | "jpg2.su"
            ) =>
        {
            url.set_host(Some(site)).map_err(|_| Error::InvalidUrl)?;
        }
        _ => {}
    }
    let id = identity(site, host, &original, &fid);
    Ok(Link {
        site,
        url,
        fid,
        id,
        key,
        original,
    })
}

pub(super) fn is_cake(site: &str) -> bool {
    matches!(
        site,
        "filmexnxx.net"
            | "pornoxnxx.video"
            | "rubias19.red"
            | "redporn.video"
            | "voglioporno.gratis"
            | "xnxxvideos.gratis"
            | "xxxbucetas.net"
    )
}

#[must_use]
pub fn is_file(url: &str) -> bool {
    parse(url).is_ok()
}
#[must_use]
pub fn site_host(url: &str) -> Option<&'static str> {
    Some(parse(url).ok()?.site)
}
pub fn canonical(url: &str) -> Result<String, Error> {
    Ok(parse(url)?.url.into())
}
pub fn link_id(url: &str) -> Result<String, Error> {
    Ok(parse(url)?.id)
}

fn identity(site: &str, host: &str, original: &Url, fid: &str) -> String {
    if site == "giphy.com"
        && !(original.path().starts_with("/media/")
            && rx!(r"^media[0-9]*\.giphy\.com$").is_match(host))
    {
        first(
            rx!(r"^/gifs/([A-Za-z0-9-]+-)[A-Za-z0-9]+$"),
            original.path(),
        )
        .map_or_else(
            || original.to_string(),
            |slug| format!("giphy.com://{slug}"),
        )
    } else if site == "vids.myspace.com"
        && host.trim_start_matches("www.") == "mediaservices.myspace.com"
    {
        format!("{}://myspace.com/video/{fid}", original.scheme())
    } else if site == "vids.myspace.com" || is_cake(site) {
        original.to_string()
    } else {
        format!("{site}://{fid}")
    }
}
