use super::{Error, Url};
use crate::hostweb::text::rx;

pub const ALL_DOMAINS: &[&str] = &[
    "buzzheavier.com",
    "bzzhr.co",
    "bzzhr.to",
    "fuckingfast.net",
    "fuckingfast.co",
    "qiwi.gg",
    "spyderrock.com",
    "krakenfiles.com",
    "workupload.com",
    "vikingfile.com",
    "vik1ngf1le.online",
    "vikingf1le.us.to",
    "vik1ngfile.site",
    "ranoz.gg",
    "rootz.so",
    "filebin.net",
    "transfer.sh",
    "sourceforge.net",
    "sourceforgedecrypted.net",
    "swisstransfer.com",
];

pub(super) struct Link {
    pub host: &'static str,
    pub id: String,
    pub url: Url,
}

fn domain(host: &str) -> Option<&'static str> {
    let raw = host.strip_prefix("www.").unwrap_or(host);
    match raw {
        "en.workupload.com" if host == raw => Some("workupload.com"),
        "bzzhr.co" | "bzzhr.to" => Some("buzzheavier.com"),
        "spyderrock.com" => Some("qiwi.gg"),
        "vik1ngf1le.online" | "vikingf1le.us.to" | "vik1ngfile.site" => Some("vikingfile.com"),
        "sourceforgedecrypted.net" => Some("sourceforge.net"),
        _ => ALL_DOMAINS.iter().copied().find(|v| *v == raw),
    }
}

fn source_path(url: &Url) -> Option<String> {
    if url.path() == "/settings/mirror_choices" {
        let field = |name: &str| {
            url.query_pairs()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.into_owned())
        };
        let project = field("projectname")?;
        let file = field("filename")?;
        if !rx!(r"^[a-z0-9_-]+$").is_match(&project)
            || file.is_empty()
            || file.contains(['?', '#', '\\'])
            || file.split('/').any(|s| matches!(s, "." | ".."))
        {
            return None;
        }
        return Some(format!(
            "/projects/{project}/files/{}",
            file.trim_start_matches('/')
        ));
    }
    let path = url
        .path()
        .trim_end_matches('/')
        .trim_end_matches("/stats/timeline")
        .trim_end_matches("/stats");
    rx!(r"^/projects/[^/]+/files/.+")
        .is_match(path)
        .then(|| path.to_owned())
}

impl Link {
    pub fn parse(input: &Url) -> Option<Self> {
        if !matches!(input.scheme(), "http" | "https")
            || input.port().is_some()
            || !input.username().is_empty()
            || input.password().is_some()
        {
            return None;
        }
        let host = domain(input.host_str()?)?;
        let path = input
            .path()
            .strip_suffix('/')
            .unwrap_or_else(|| input.path());
        let pattern = match host {
            "buzzheavier.com" | "fuckingfast.net" | "fuckingfast.co" => rx!(r"^/([a-z0-9]{12})$"),
            "qiwi.gg" => rx!(r"^/file/([a-z0-9_-]+)$"),
            "krakenfiles.com" => rx!(r"^/view/([a-z0-9]+)/file\.html$"),
            "workupload.com" => rx!(r"^/(?:file|start|report)/([a-z0-9]+)$"),
            "vikingfile.com" => rx!(r"^/f/([a-z0-9]{10})$"),
            "ranoz.gg" => rx!(r"^/file/([a-z0-9]{8})$"),
            "rootz.so" => rx!(r"^/d/([a-z0-9]+)$"),
            "filebin.net" => rx!(r"^/(?:qr/)?([a-z0-9]{12,})$"),
            "transfer.sh" => rx!(r"^/([a-z0-9]{5,})/[^/]+$"),
            "swisstransfer.com" => rx!(r"^/dl?/([a-z0-9-]+)$"),
            "sourceforge.net" => rx!(r"^/(.+)$"),
            _ => return None,
        };
        let id = crate::hostweb::text::first(pattern, path)?.to_owned();
        let mut url = Url::parse(&format!("https://{host}/")).ok()?;
        match host {
            "workupload.com" => url.set_path(&format!("/file/{id}")),
            "filebin.net" => url.set_path(&id),
            "sourceforge.net" => url.set_path(&source_path(input)?),
            "fuckingfast.co" if input.fragment().is_some_and(|f| f.contains('/')) => return None,
            _ => url.set_path(path),
        }
        Some(Self { host, id, url })
    }

    pub fn key(&self) -> String {
        match self.host {
            "sourceforge.net" => self.url.as_str().to_owned(),
            "transfer.sh" => format!("transfer_sh://{}", self.id),
            "swisstransfer.com" => format!("swisstransfer.com://link/{}", self.id),
            _ => format!("{}://{}", self.host, self.id),
        }
    }

    pub fn pages(&self) -> fn(&str) -> bool {
        match self.host {
            "buzzheavier.com" => |h| domain(h) == Some("buzzheavier.com"),
            "fuckingfast.net" => |h| domain(h) == Some("fuckingfast.net"),
            "fuckingfast.co" => |h| domain(h) == Some("fuckingfast.co"),
            "qiwi.gg" => |h| domain(h) == Some("qiwi.gg"),
            "krakenfiles.com" => |h| domain(h) == Some("krakenfiles.com"),
            "workupload.com" => |h| domain(h) == Some("workupload.com"),
            "vikingfile.com" => |h| domain(h) == Some("vikingfile.com"),
            "ranoz.gg" => |h| domain(h) == Some("ranoz.gg"),
            "rootz.so" => |h| domain(h) == Some("rootz.so"),
            "filebin.net" => |h| domain(h) == Some("filebin.net"),
            "transfer.sh" => |h| domain(h) == Some("transfer.sh"),
            "sourceforge.net" => |h| domain(h) == Some("sourceforge.net"),
            "swisstransfer.com" => |h| domain(h) == Some("swisstransfer.com"),
            _ => |_| false,
        }
    }
}

pub(super) fn join(base: &Url, path: &str) -> Result<Url, Error> {
    if path.trim().is_empty() {
        return Err(Error::Invalid);
    }
    base.join(path).map_err(|_| Error::Invalid)
}

#[must_use]
pub fn is_file(url: &Url) -> bool {
    Link::parse(url).is_some()
}
#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    Some(Link::parse(url)?.key())
}
#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    Some(Link::parse(url)?.url)
}
#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    Some(Link::parse(url)?.host)
}
