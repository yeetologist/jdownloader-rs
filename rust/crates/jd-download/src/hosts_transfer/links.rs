use super::{Url, on_domain, rx};

const DITCH: &[&str] = &[
    "fileditchfiles.st",
    "fileditchfiles.me",
    "fileditchvids.st",
    "fileditch.com",
    "new.fileditch.com",
    "theditch.st",
    "embedditch.st",
    "lumitakesomega3daily.xyz",
    "itsfileditchfiles.st",
];
pub const ALL_DOMAINS: &[&str] = &[
    "upload.ee",
    "ufile.io",
    "uploadfiles.io",
    DITCH[0],
    DITCH[1],
    DITCH[2],
    DITCH[3],
    DITCH[4],
    DITCH[5],
    DITCH[6],
    DITCH[7],
    DITCH[8],
    "files.fm",
    "filemail.com",
    "fil.email",
    "jumpshare.com",
    "sendgb.com",
    "transfernow.net",
    "fromsmash.com",
    "easyupload.io",
    "dropmefiles.com",
    "transfer.it",
    "gigafile.nu",
    "modsfire.com",
];

pub(super) struct Link {
    pub host: &'static str,
    pub url: Url,
    pub fid: String,
    pub extra: String,
}

pub(super) fn allowed(site: &str, h: &str) -> bool {
    on_domain(h, site)
        || match site {
            "fileditchfiles.st" => DITCH.iter().any(|d| on_domain(h, d)),
            "ufile.io" => on_domain(h, "uploadfiles.io"),
            "filemail.com" => on_domain(h, "fil.email"),
            "fromsmash.com" => {
                on_domain(h, "fromsmash.co") || on_domain(h, "s3.eu-central-1.amazonaws.com")
            }
            "transfer.it" => on_domain(h, "mega.co.nz") || on_domain(h, "mega.nz"),
            "sendgb.com" => on_domain(h, "r2.cloudflarestorage.com"),
            _ => false,
        }
}

fn domain(h: &str) -> Option<&'static str> {
    if DITCH.contains(&h) {
        return Some(DITCH[0]);
    }
    let (sub, root) = h.split_once('.').unwrap_or_default();
    if rx!(r"^\w+$").is_match(sub) {
        match root {
            "ufile.io" | "uploadfiles.io" => return Some("ufile.io"),
            "files.fm" => return Some("files.fm"),
            "gigafile.nu" if sub.bytes().all(|b| b.is_ascii_digit()) => return Some("gigafile.nu"),
            _ => {}
        }
    }
    if root == "fromsmash.com" && rx!(r"^[\w-]+$").is_match(sub) {
        return Some("fromsmash.com");
    }
    match h.strip_prefix("www.").unwrap_or(h) {
        "fil.email" => Some("filemail.com"),
        "uploadfiles.io" => Some("ufile.io"),
        "transfer.it" if h != "transfer.it" => None,
        "gigafile.nu" => None,
        d if DITCH.contains(&d) => None,
        d => ALL_DOMAINS.iter().copied().find(|x| *x == d),
    }
}

fn parts(host: &str, url: &Url) -> Option<(String, String)> {
    let raw = &url[url::Position::BeforePath..];
    let pattern = match host {
        "upload.ee" => rx!(r"^/files/([0-9]+)/([^/?#]+)\.html$"),
        "ufile.io" => rx!(r"^/([a-z0-9]{2,})$"),
        "fileditchfiles.st" if raw.starts_with("/file.php?") => {
            rx!(r"^/file\.php\?f=/([a-z0-9]{3,})/([^/#?]+)$")
        }
        "fileditchfiles.st" if raw.matches('/').count() == 1 => rx!(r"^/([a-z0-9]{8})$"),
        "fileditchfiles.st" => rx!(r"^/[^/?#]+/([a-f0-9]+)/([^/?#]+)(?:\?fdrh=[^&#]+)?$"),
        "files.fm" if raw.starts_with("/f/") => rx!(r"^/f/([a-z0-9]+)$"),
        "files.fm" => rx!(r"^/down\.php\?i=([a-z0-9]+)(?:&n=([^/#]+))?$"),
        "filemail.com" if url.host_str()?.ends_with("fil.email") => rx!(r"^/([a-z0-9]+)$"),
        "filemail.com" => rx!(r"^/d/([a-z0-9]+)$"),
        "jumpshare.com" => rx!(r"^/(?:share|s|v)/([a-z0-9]+)(?:\?b=[^#]+)?$"),
        "sendgb.com" => rx!(r"^/(?:(?:[a-z]{2}/)?download/|upload/\?utm_source=)?([a-z0-9]+)$"),
        "transfernow.net" if raw.starts_with("/dl/") => rx!(r"^/dl/([a-z0-9]+)(?:/([a-z0-9]+))?$"),
        "transfernow.net" => {
            rx!(r"^/[a-z]{2,}/dltransfer\?utm_source=([a-z0-9]+)(?:&utm_medium=([a-z0-9]+))?$")
        }
        "fromsmash.com" => rx!(r"^/([^/?#]+)#fileid=([a-z0-9_-]+)$"),
        "easyupload.io" => rx!(r"^/([a-z0-9_-]+)$"),
        "dropmefiles.com" => rx!(r"^/([a-z0-9]{3,})$"),
        "transfer.it" => rx!(r"^/t/([a-z0-9_-]{12,})$"),
        "gigafile.nu" => rx!(r"^/([0-9]+-[a-z0-9]+)$"),
        "modsfire.com" => rx!(r"^/([a-z0-9]+)$"),
        _ => return None,
    };
    let c = pattern.captures(raw)?;
    Some((
        c.get(1)?.as_str().to_owned(),
        c.get(2).map_or("", |m| m.as_str()).to_owned(),
    ))
}

pub(super) fn parse(input: &Url) -> Option<Link> {
    if !matches!(input.scheme(), "https" | "http")
        || input.port().is_some()
        || !input.username().is_empty()
        || input.password().is_some()
    {
        return None;
    }
    let host = domain(input.host_str()?)?;
    let (fid, extra) = parts(host, input)?;
    let mut url = input.clone();
    url.set_scheme("https").ok()?;
    match host {
        "upload.ee" => url.set_host(Some("www.upload.ee")).ok()?,
        "files.fm" => url = Url::parse(&format!("https://files.fm/f/{fid}")).ok()?,
        "transfernow.net" => {
            url = Url::parse(&format!("https://www.transfernow.net/dl/{fid}")).ok()?;
            if !extra.is_empty() {
                url.path_segments_mut().ok()?.push(&extra);
            }
        }
        _ => {}
    }
    Some(Link {
        host,
        url,
        fid,
        extra,
    })
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    Some(parse(url)?.url)
}
#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    Some(parse(url)?.host)
}
#[must_use]
pub fn is_file(url: &Url) -> bool {
    parse(url).is_some()
}
#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    let Link {
        host, fid, extra, ..
    } = parse(url)?;
    Some(match host {
        "fromsmash.com" => format!("{host}://{fid}_{extra}"),
        "files.fm" | "filemail.com" => fid,
        "ufile.io" => format!("://{host}{fid}"),
        _ => format!("{host}://{fid}"),
    })
}
