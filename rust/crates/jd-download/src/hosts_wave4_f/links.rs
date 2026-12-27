use super::{Error, Url, first, on_domain, rx, validate};

pub const ALL_DOMAINS: &[&str] = &[
    "dj1234.com",
    "mvpdj.com",
    "mvpdj.cn",
    "rtve.es",
    "shutterstock.com",
    "focus.de",
    "huaban.com",
    "doublej.net.au",
    "abc.net.au",
    "filehorse.com",
    "mac.filehorse.com",
    "player.bfi.org.uk",
    "77file.com",
    "77disk.com",
    "f95zone.to",
    "xup.in",
    "xup.to",
    "onlinetvrecorder.com",
    "uupload.ir",
    "oracle.com",
    "updates.oracle.com",
    "trinimixzone.com",
    "my.mail.ru",
    "videoapi.my.mail.ru",
    "api.video.mail.ru",
];

fn recorder(h: &str) -> bool {
    rx!(r"^(?:www\.)?81\.95\.11\.[0-9]{1,2}$").is_match(h)
}

pub(super) fn allowed(site: &str, h: &str) -> bool {
    on_domain(h, site)
        || match site {
            "dj1234.com" => on_domain(h, "mvpdj.com") || on_domain(h, "mvpdj.cn"),
            "77file.com" => on_domain(h, "77disk.com"),
            "xup.in" => on_domain(h, "xup.to"),
            "doublej.net.au" => on_domain(h, "abc.net.au") || on_domain(h, "abcradio.net.au"),
            "focus.de" => {
                on_domain(h, "delight-vr.com")
                    || on_domain(h, "glomex.com")
                    || on_domain(h, "video-cdn.net")
            }
            "my.mail.ru" => on_domain(h, "mail.ru") || on_domain(h, "mycdn.me"),
            "onlinetvrecorder.com" => recorder(h),
            _ => false,
        }
}
pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub key: String,
    pub fid: String,
}

fn identify(u: &Url) -> Option<(&'static str, &str)> {
    let h = u.host_str()?;
    let d = h.strip_prefix("www.").unwrap_or(h);
    let p = &u[url::Position::BeforePath..];
    let http = u.scheme() == "http";
    let (site, re) = match d {
        "dj1234.com" | "mvpdj.com" | "mvpdj.cn" => (
            "dj1234.com",
            rx!(r"^/(?:song/player/|music/info-)([0-9]+)$"),
        ),
        "rtve.es" if p.starts_with("/infantil/") => (
            "rtve.es",
            rx!(r"^/infantil/serie/[^/]+/video/[^/]+/([0-9]+)/$"),
        ),
        "rtve.es" => (
            "rtve.es",
            rx!(
                r"^/(?:alacarta|play)/(?:videos|audios)/[a-z0-9_-]+/[a-z0-9_-]+/([0-9]+)/?(?:\?modl=COMTS)?$"
            ),
        ),
        "shutterstock.com" if http => {
            ("shutterstock.com", rx!(r"^/pic-([0-9]+)/[a-z0-9-]+\.html$"))
        }
        "focus.de" => ("focus.de", rx!(r"^/(.+)$")),
        "huaban.com" => ("huaban.com", rx!(r"^/pins/([0-9]+)$")),
        "doublej.net.au" => ("doublej.net.au", rx!(r"^/programs/[a-z0-9-]+/(.+)$")),
        "abc.net.au" if !http => (
            "doublej.net.au",
            rx!(r"^/doublej/programs/[a-z0-9-]+/[a-z0-9-]+/([0-9]+)$"),
        ),
        "filehorse.com" | "mac.filehorse.com" => (
            "filehorse.com",
            rx!(r"^/download-([a-z0-9-]+)/(?:[0-9]+/)?$"),
        ),
        "player.bfi.org.uk" => ("player.bfi.org.uk", rx!(r"^/film/([a-z0-9-]+)$")),
        "77file.com" | "77disk.com" => (
            "77file.com",
            rx!(r"^/(?:(?:s|down)/([a-z0-9]+)|(?:file|down)/([^/]+\.html))$"),
        ),
        "xup.in" | "xup.to" => ("xup.in", rx!(r"^/dl,([0-9]+)(?:/[^/]+/?)?$")),
        "uupload.ir" => ("uupload.ir", rx!(r"^/view/([^/]+)$")),
        _ if http && recorder(h) => (
            "onlinetvrecorder.com",
            rx!(r#"^/download/[0-9]+/[0-9]+/[0-9]+/[a-f0-9]{32}/de/([^<>"/]+)$"#),
        ),
        _ if h == "updates.oracle.com" && p.starts_with("/Orion/Services/download/") => (
            "oracle.com",
            rx!(r"^/Orion/Services/download/.*?\?aru=[0-9]+&patch_file=([^&]+)(?:&.*)?$"),
        ),
        _ if on_domain(h, "oracle.com") => (
            "oracle.com",
            rx!(r"^/.*?download\?fileName=([^&]+)&token=.+$"),
        ),
        _ if h == "my.mail.ru" && http && p.starts_with("/jdeatme") => {
            ("my.mail.ru", rx!(r"^/jdeatme([0-9]+)$"))
        }
        _ if h == "my.mail.ru" => (
            "my.mail.ru",
            rx!(
                r#"^/(?:[^<>"]*?video/top#video=/[a-z0-9_-]+/[a-z0-9_-]+/[a-z0-9_-]+/([0-9]+)|[^<>"]*?video/[^<>"]*?/([0-9]+)\.html|video/embed/-?([0-9]+))$"#
            ),
        ),
        _ => return None,
    };
    let captures = re.captures(p)?;
    Some((site, captures.iter().skip(1).flatten().next()?.as_str()))
}

fn normalize_mail(u: &Url) -> Option<Url> {
    let re = match u.host_str()? {
        "api.video.mail.ru" | "videoapi.my.mail.ru" => {
            rx!(r"^/videos/embed/([^/]+/[^/]+)/([a-z0-9_-]+/[0-9]+)\.html$")
        }
        "my.mail.ru" => rx!(r"^/([^/]+/[^/]+)/video/embed/([a-z0-9_-]+/[0-9]+)$"),
        _ => return None,
    };
    let c = re.captures(&u[url::Position::BeforePath..])?;
    Url::parse(&format!(
        "https://my.mail.ru/{}/video/{}.html",
        &c[1], &c[2]
    ))
    .ok()
}

pub(super) fn parse(input: &str) -> Result<Link, Error> {
    let mut u = Url::parse(input).map_err(|_| Error::InvalidUrl)?;
    if !matches!(u.scheme(), "http" | "https")
        || u.port().is_some()
        || u.password().is_some()
        || !u.username().is_empty()
    {
        return Err(Error::InvalidUrl);
    }
    if let Some(original) = normalize_mail(&u) {
        u = original;
    }
    let (site, id) = identify(&u).ok_or(Error::InvalidUrl)?;
    let fid = id.to_owned();
    let key = match site {
        "dj1234.com" => {
            u = Url::parse(&format!("https://www.dj1234.com/music/info-{fid}"))
                .map_err(|_| Error::InvalidUrl)?;
            format!("mvpdj_com://{fid}")
        }
        "huaban.com" => format!("huabancom://{fid}"),
        "rtve.es" | "xup.in" | "uupload.ir" => format!("{site}://{fid}"),
        "77file.com" if !u.path().starts_with("/file/") => {
            u.set_path(&format!("/s/{fid}"));
            format!("{site}://{fid}")
        }
        "my.mail.ru" if first(rx!(r"([0-9]+)\.html$"), u.path()).is_some() => {
            format!("{site}://{fid}")
        }
        _ => u.to_string(),
    };
    validate(site, &u)?;
    Ok(Link {
        site,
        url: u,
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
