use super::{Error, Url, first, rx};
pub const ALL_DOMAINS: &[&str] = &[
    "upload.city",
    "novelcool.com",
    "vidsonic.net",
    "bibeltv.de",
    "filestore.to",
    "slideshare.net",
    "9cloud.us",
    "stackstorage.com",
    "idrive.com",
    "wrzuta.net",
    "zerofs.link",
    "streamup.ws",
    "streamup.cc",
    "strmup.to",
    "vizey.co",
    "uploadcafe.com",
    "windfiles.com",
    "lixstream.com",
    "boxlinkqrr.com",
    "boxlinksgc.com",
    "filevideopmk.com",
    "vidcloudkix.com",
    "lix0.org",
    "dood-hd.com",
    "doodmv.com",
    "doodmv.net",
    "doodtv.net",
    "doodme.org",
    "doodlix.org",
    "poopmv.com",
    "poopmv.net",
    "poopmv.org",
    "poopxy.com",
    "videymv.com",
    "videymv.net",
    "videy.tv",
    "videy.red",
    "videypro.live",
    "videyio.com",
    "videyii.co",
    "videyaio.com",
    "vdey.org",
    "vide0.me",
    "video0.me",
    "vide-q.com",
    "videq.io",
    "videqlink.org",
    "cdnvideq.net",
    "openvideoqrr.com",
    "videb.org",
    "videk.org",
    "vidbre.org",
    "vidcloudmv.org",
    "vidcloudmv.net",
    "vidcloudtv.net",
    "teramv.com",
    "teratvs.org",
    "teraboxtv.net",
    "pidey.io",
    "aidey.tv",
    "avdeq.ink",
    "doey07s.com",
    "doey07sto.com",
    "linkvideowvd.com",
    "linkvideorex.com",
    "streamkithmc.com",
    "streamkitjwj.com",
    "videotwimg.app",
    "video-twimg.xyz",
    "video-twimg.video",
    "video.twimg.org",
    "video.twlmg.org",
    "cdn.twimg.org",
    "cdn.twlmg.org",
    "twimg.org",
    "twlmg.org",
    "tw-img.video",
    "tw-img.live",
    "tvidey.tv",
    "cdn.tvidey.tv",
    "tvimg.net",
    "video.tvimg.net",
    "twimgapp.com",
];
pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub key: String,
}
impl Link {
    pub fn id(&self) -> String {
        let Self { site, url, key } = self;
        match *site {
            "stackstorage.com" if url.path().starts_with("/fileid/") || url.query().is_some() => {
                format!("stackstorage://file/{key}")
            }
            "novelcool.com" | "slideshare.net" | "stackstorage.com" | "idrive.com" => {
                url.as_str().to_owned()
            }
            _ => format!("{site}://{key}"),
        }
    }
}
fn domain(host: &str) -> Option<&'static str> {
    let name = host.strip_prefix("www.").unwrap_or(host);
    if let Some((sub, d)) = host.split_once('.') {
        match d {
            "stackstorage.com" if rx!(r"^[a-z0-9_-]+$").is_match(sub) => {
                return Some("stackstorage.com");
            }
            "slideshare.net" | "novelcool.com" if rx!(r"^[a-z0-9_]+$").is_match(sub) => {
                return ALL_DOMAINS.iter().copied().find(|x| *x == d);
            }
            _ => (),
        }
    }
    let domain = ALL_DOMAINS.iter().copied().find(|x| *x == name)?;
    Some(match domain {
        "streamup.cc" | "strmup.to" => "streamup.ws",
        d if lix(d) => "lixstream.com",
        d => d,
    })
}
pub(super) fn lix(d: &str) -> bool {
    ALL_DOMAINS
        .iter()
        .skip_while(|x| **x != "lixstream.com")
        .any(|x| *x == d)
}
fn fid<'a>(site: &str, url: &'a Url) -> Option<&'a str> {
    let p = &url[url::Position::BeforePath..url::Position::AfterQuery];
    match site {
        "upload.city" => first(rx!(r"^/([a-z0-9]{10,})/(?:file|preview)$"), p),
        "novelcool.com" => first(rx!(r"^/chapter/[a-z0-9-]+/([0-9]+)-[0-9]+\.html$"), p),
        "vidsonic.net" => first(rx!(r"(?-i)^/[de]/([a-z0-9]{12})$"), p),
        "bibeltv.de" => first(rx!(r"^/mediathek/videos/crn/([0-9]+)$"), p)
            .or_else(|| first(rx!(r"^/mediathek/videos/([0-9]+)-[a-z0-9-]+$"), p))
            .or_else(|| first(rx!(r"^/mediathek/videos/[a-z0-9-]+-([0-9]+)$"), p)),
        "filestore.to" => first(rx!(r"(?-i)^/\?d=([A-Z0-9]+)$"), p),
        "slideshare.net" if !p.starts_with("/category/") => first(
            rx!(r"^/(slideshow/[a-z0-9-]+/[0-9]+|[a-z0-9_-]+/[a-z0-9_-]+)$"),
            p,
        ),
        "9cloud.us" => first(rx!(r"^/download/([0-9]+(?:/[0-9]+)?)$"), p),
        "stackstorage.com" if url.host_str() == Some(site) => first(rx!(r"^/fileid/([0-9]+)$"), p),
        "stackstorage.com" => first(rx!(r"^/s/[a-z0-9_-]+\?dir=[^&]+&node-id=([0-9]+)$"), p)
            .or_else(|| first(rx!(r"^/s/([a-z0-9_-]+)$"), p)),
        "idrive.com" => first(rx!(r"^/idrive/sh/sh/([a-z0-9]{2,})(?:/[^?]+)?$"), p)
            .or_else(|| first(rx!(r"^/idrive/sh/sh\?k=([a-z0-9]{2,})$"), p)),
        "wrzuta.net" => first(rx!(r"^/file/([a-z0-9]{20})(?:/[^/?]+)?$"), p),
        "zerofs.link" => first(rx!(r"^/f/([a-z0-9]{16,})/?$"), p),
        "streamup.ws" => first(rx!(r"^/(?:v/)?([a-z0-9]{13})$"), p),
        "vizey.co" => first(rx!(r"^/e/([a-z0-9]{10,})$"), p),
        "uploadcafe.com" => first(rx!(r"^/(?:download/)?([a-z0-9]+)$"), p),
        "windfiles.com" => first(rx!(r"(?-i)^/share/(?:pwd/\?shareId=)?([a-z0-9]{14})$"), p),
        "lixstream.com" => first(rx!(r"^/[es]/[a-z0-9]{8,}\?p=[0-9]+&f=([a-f0-9-]{32,})$"), p)
            .or_else(|| first(rx!(r"^/[es]/([a-z0-9]{8,})$"), p)),
        _ => None,
    }
}
pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || url.password().is_some()
        || !url.username().is_empty()
    {
        return Err(Error::InvalidUrl);
    }
    let site = url.host_str().and_then(domain).ok_or(Error::InvalidUrl)?;
    let key = fid(site, &url).ok_or(Error::InvalidUrl)?.to_owned();
    url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    url.set_fragment(None);
    let path = match site {
        "upload.city" => Some(format!("/{key}/file")),
        "vidsonic.net" => Some(format!("/d/{key}")),
        "windfiles.com" => Some(format!("/share/{key}")),
        "streamup.ws" => Some(format!("/{key}")),
        _ => None,
    };
    if let Some(path) = path {
        url.set_host(Some(site)).map_err(|_| Error::InvalidUrl)?;
        url.set_path(&path);
        url.set_query(None);
    }
    Ok(Link { site, url, key })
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
    Ok(parse(url)?.id())
}
