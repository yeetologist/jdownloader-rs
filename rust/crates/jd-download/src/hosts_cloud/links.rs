use super::{Url, first, rx};
use crate::providers::on_domain;

macro_rules! sites {
    ($($site:ident: [$main:literal $(,$alias:literal)*] => [$($cdn:literal),*]),*) => {
        #[derive(Clone,Copy,Debug,Eq,PartialEq)]
        pub(super) enum Site {$($site),*}
        pub const ALL_DOMAINS:&[&str]= &[$($main,$($alias,)*)*];
        impl Site {
            pub(super) const fn host(self)-> &'static str { match self {$(Self::$site=>$main,)*} }
            fn find(domain:&str)->Option<Self> { match domain {$($main $(|$alias)* => Some(Self::$site),)* _=>None} }
            pub(super) fn allowed(self)->fn(&str)->bool {
                match self {$(Self::$site=> |host| [$main,$($alias,)*$($cdn,)*].iter().any(|d|on_domain(host,d)),)*}
            }
        }
    };
}
sites! {
    Fichier: [
        "1fichier.com",
        "alterupload.com",
        "cjoint.net",
        "desfichiers.net",
        "desfichiers.com",
        "dfichiers.com",
        "megadl.fr",
        "mesfichiers.org",
        "piecejointe.net",
        "pjointe.com",
        "tenvoi.com",
        "dl4free.com"
    ] => [],
    Box: [
        "box.com",
        "box.net"
    ] => ["boxcloud.com", "boxcdn.net"],
    Ice: [
        "icedrive.net"
    ] => ["icedrive.com"],
    Cloud: [
        "pcloud.com",
        "pcloud.link",
        "pc.cd"
    ] => ["pcloudusercontent.com"],
    Send: [
        "sendspace.com"
    ] => [],
    Transfer: [
        "wetransfer.com",
        "we.tl"
    ] => ["wetransfer.net", "wetransferusercontent.com"],
    Dropbox: [
        "dropbox.com",
        "dropboxusercontent.com"
    ] => [],
    Stream: [
        "streamtape.com",
        "streamtape.cc",
        "streamtape.net",
        "streamtape.to",
        "tapecontent.net",
        "strtape.tech",
        "strcloud.in",
        "strcloud.club",
        "strcloud.link",
        "shavetape.cash",
        "streamta.pe",
        "strtpe.link",
        "streamadblocker.xyz",
        "strtape.cloud",
        "tapeadvertisement.com",
        "streamta.site",
        "streamtape.xyz",
        "watchadsontape.com",
        "advtpe.com",
        "tpead.net"
    ] => [],
    Mix: [
        "mixdrop.ag",
        "mixdrop.co",
        "mixdrop.to",
        "mixdrop.top",
        "mixdrop.club",
        "mixdrop.sx",
        "mixdrop.bz",
        "mixdroop.bz",
        "mixdrop.vc",
        "mdy48tn97.com",
        "mdbekjwqa.pw",
        "mdfx9dc8n.net",
        "mdzsmutpcvykb.net",
        "mixdrop.ms",
        "mixdrop.is",
        "mixdrop.si",
        "mixdrop.ps",
        "mixdrop.my",
        "mixdrop.sn",
        "mixdrop.cfd",
        "mixdrop.cv",
        "mixdrop23.net",
        "mxdrop.to",
        "m1xdrop.net",
        "m1xdrop.com",
        "m1xdrop.bz",
        "m1xdrop.click",
        "mixdrp.click",
        "miixdrop.net",
        "miiixdrop.net",
        "miiiixdrop.net",
        "miixdrop.com",
        "miixdrop.top",
        "mixdrop.vip",
        "mxdrop.sx",
        "mxdrop.top",
        "mxdrop.click",
        "md3b0j6hj.com",
        "mixdroop.co",
        "mixdrop.ch",
        "mixdrop.gl",
        "mixdrp.co",
        "mixdrp.to"
    ] => ["mixdropusercontent.com", "mdelivery.net"],
    Pix: [
        "pixhost.cc",
        "pixhost.to",
        "pixho.st",
        "workingproxy.link"
    ] => [],
    Sound: [
        "soundgasm.net"
    ] => [],
    Sync: [
        "4sync.com"
    ] => []
}
const DEAD_MIX: &[&str] = &[
    "mixdrop.co",
    "md3b0j6hj.com",
    "mixdroop.bz",
    "mixdroop.co",
    "mixdrop.bz",
    "mixdrop.ch",
    "mixdrop.gl",
    "mixdrop.sx",
    "mixdrop.to",
    "mixdrop.vc",
    "mixdrp.co",
    "mixdrp.to",
    "mixdrop.is",
    "mixdrop.ms",
];

pub(super) struct Link {
    pub site: Site,
    pub url: Url,
    pub key: String,
    pub id: String,
}
pub(super) fn valid(url: &Url) -> bool {
    url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && matches!(url.scheme(), "http" | "https")
}
fn key<'a>(site: Site, url: &'a Url, domain: &str) -> Option<&'a str> {
    let path = url.path();
    match site {
        Site::Fichier if path == "/" => first(rx!(r"^([a-z0-9]{5,20})(?:&|$)"), url.query()?),
        Site::Box => first(
            rx!(r"^/s(?:hared)?/(?:[a-z0-9]{20}|[a-z0-9]{32})/file/([0-9]+)/?$"),
            path,
        ),
        Site::Ice => first(rx!(r"^/file/([0-9]+)/?$"), path)
            .or_else(|| first(rx!(r"^/0/([a-z0-9]+)/?$"), path)),
        Site::Cloud if path == "/publink/show" => {
            first(rx!(r"^code=([a-z0-9]+)(?:&|$)"), url.query()?)
        }
        Site::Cloud if path == "/" => first(
            rx!(r"^page=publink&code=([a-z0-9]+)(?:&|$)"),
            url.fragment()?,
        ),
        Site::Send => first(rx!(r"^/(?:file|pro/dl)/([a-z0-9]+)/?$"), path),
        Site::Transfer
            if domain == "we.tl"
                || matches!(
                    url.host_str()?,
                    "shorturls.wetransfer.com" | "go.wetransfer.com"
                ) =>
        {
            first(rx!(r"^/([a-z0-9_-]+)/?$"), path)
        }
        Site::Transfer => first(
            rx!(r"^/downloads/([a-f0-9]{46}/(?:[a-f0-9]{46}/)?[a-f0-9]{4,12})/?$"),
            path,
        ),
        Site::Dropbox => first(
            rx!(r"^/((?:s|scl/fi)/[a-z0-9_-]+/[^/]+|sh/[^/]+/[^/]+/[^/]+)$"),
            path,
        ),
        Site::Stream => first(rx!(r"^/(?:v|e)/([a-z0-9_-]+)(?:/[^/]*)?$"), path),
        Site::Mix => first(rx!(r"^/(?:f|e|emb)/([a-z0-9]+)/?$"), path),
        Site::Pix => first(
            rx!(r"^/(?:show|thumbs|images)/([0-9]+/[0-9]+_[^/<>]+)$"),
            path,
        ),
        Site::Sound => first(rx!(r"^/u/([^/]+/[^/]+)/?$"), path),
        Site::Sync => first(
            rx!(r"^/(?:file|rar|video|web/directDownload)/([a-z0-9_-]+)(?:/[^/]*)?$"),
            path,
        ),
        _ => None,
    }
}
pub(super) fn parse(input: &Url) -> Option<Link> {
    if !valid(input) {
        return None;
    }
    let host = input.host_str()?;
    let domain = ALL_DOMAINS.iter().copied().find(|d| on_domain(host, d))?;
    let site = Site::find(domain)?;
    let prefix = host.strip_suffix(domain)?;
    if !matches!(prefix, "" | "www.")
        && !match site {
            Site::Box => rx!(r"^(?:[a-z0-9_]+\.)+$").is_match(prefix),
            Site::Pix | Site::Cloud | Site::Send | Site::Transfer => {
                rx!(r"^[a-z0-9_-]+\.$").is_match(prefix)
            }
            Site::Dropbox => matches!(prefix, "dl." | "dl-web."),
            _ => false,
        }
    {
        return None;
    }
    let key = key(site, input, domain)?.to_owned();
    let mut url = input.clone();
    url.set_scheme("https").ok()?;
    url.set_fragment(None);
    if site != Site::Dropbox {
        url.set_query(None);
    }
    match site {
        Site::Fichier => {
            url.set_host(Some(domain)).ok()?;
            url.set_query(Some(&key));
        }
        Site::Box => {
            url.set_host(Some(&format!("{prefix}box.com"))).ok()?;
            url.set_path(
                &input
                    .path()
                    .trim_end_matches('/')
                    .replacen("/shared/", "/s/", 1),
            );
        }
        Site::Cloud => {
            url.set_path("/publink/show");
            url.set_query(Some(&format!("code={key}")));
        }
        Site::Send => url.set_host(Some("www.sendspace.com")).ok()?,
        Site::Sync => {
            url.set_host(Some("www.4sync.com")).ok()?;
            url.set_path(&format!("/file/{key}"));
        }
        Site::Pix => {
            url.set_host(Some(if domain == "pixhost.to" {
                site.host()
            } else {
                domain
            }))
            .ok()?;
            url.set_path(&format!("/show/{key}"));
        }
        Site::Mix => {
            if DEAD_MIX.contains(&domain) {
                url.set_host(Some(site.host())).ok()?;
            }
            url.set_path(&format!("/f/{key}"));
        }
        Site::Dropbox => {
            url.set_host(Some("www.dropbox.com")).ok()?;
            let params = input.query_pairs().filter(|(k, _)| k != "dl" && k != "raw");
            url.set_query(None);
            url.query_pairs_mut()
                .extend_pairs(params)
                .append_pair("dl", "1");
        }
        _ => {}
    }
    let id = match site {
        Site::Pix => {
            let (dir, file) = key.split_once('/')?;
            format!("pixhostto://image/{dir}_ {}", file.split_once('_')?.0)
        }
        Site::Box => format!("box.com://file/{key}"),
        Site::Dropbox => format!("dropbox://{}", url.path()),
        Site::Cloud => format!("pcloud://{key}"),
        Site::Send | Site::Sound | Site::Sync | Site::Transfer => url.as_str().to_owned(),
        _ => format!("{}://{key}", site.host()),
    };
    Some(Link { site, url, key, id })
}
#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    Some(parse(url)?.site.host())
}
#[must_use]
pub fn is_file(url: &Url) -> bool {
    parse(url).is_some()
}
#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    Some(parse(url)?.url)
}
#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    Some(parse(url)?.id)
}
