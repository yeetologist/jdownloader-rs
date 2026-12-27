mod crawl;
mod dood;
mod file;
mod page;
mod routes;
mod sites;

pub use crawl::{Crawl, Entry, Failure, collect};
pub use file::{File, Info, Variant, check};
pub use sites::{
    ALL_SITES, Content, EXTRA_DOMAINS, Feature, Flavor, KATFILE, LULUSTREAM, MY3CLOUD, SITES, Site,
    UPLOADRAR,
};

use crate::hostweb::text::{rx, url_name};
use reqwest::Url;
use std::{fmt, time::Duration};

pub const LOOPBACK_VAR: &str = "JD_XFS_LOOPBACK_PORT";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Missing,
    Premium,
    Account,
    Captcha,
    Password,
    Refused,
    Empty,
    Request,
    RateLimited(u64),
    Unavailable(u64),
    Unsupported,
    Limit,
    Page,
    Cancelled,
    Partial(usize),
}

impl Error {
    #[must_use]
    pub const fn wait(self) -> Option<Duration> {
        match self {
            Self::RateLimited(s) | Self::Unavailable(s) => Some(Duration::from_secs(s)),
            _ => None,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid => f.write_str("Invalid, unexpected or oversized file host response"),
            Self::Missing => f.write_str("File host file or folder not found"),
            Self::Premium => f.write_str("File host offers this file to premium accounts only"),
            Self::Account => f.write_str("File host requires an account for this item"),
            Self::Captcha => f.write_str("File host requires a CAPTCHA; not solved automatically"),
            Self::Password => f.write_str("File host item is password protected"),
            Self::Refused => f.write_str("File host refuses downloads of this file"),
            Self::Empty => f.write_str("File host folder is empty"),
            Self::Request => f.write_str("File host request failed"),
            Self::RateLimited(s) => write!(f, "File host download limit reached; retry in {s} s"),
            Self::Unavailable(s) => {
                write!(
                    f,
                    "File host item is temporarily unavailable; retry in {s} s"
                )
            }
            Self::Unsupported => f.write_str("File host page or download route is not supported"),
            Self::Limit => {
                f.write_str("File host folder exceeds depth, folder, page or file bounds")
            }
            Self::Page => f.write_str("Use grab --expand on file host folder links"),
            Self::Cancelled => f.write_str("File host request cancelled"),
            Self::Partial(n) => write!(f, "File host folder partially failed ({n} folders)"),
        }
    }
}

impl std::error::Error for Error {}

impl From<crate::hostweb::Fault> for Error {
    fn from(fault: crate::hostweb::Fault) -> Self {
        match fault {
            crate::hostweb::Fault::Delayed(s) => Self::RateLimited(s),
            crate::hostweb::Fault::Invalid => Self::Invalid,
            crate::hostweb::Fault::Request => Self::Request,
            crate::hostweb::Fault::Cancelled => Self::Cancelled,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlKind {
    Normal,
    File,
    Embed,
    EmbedE,
    Short,
    Official,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub site: &'static Site,
    pub kind: UrlKind,
    pub fuid: String,
    pub name: Option<String>,
    host: String,
    rest: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub site: &'static Site,
    host: String,
    path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resource {
    File(Link),
    Folder(Folder),
}

fn bare(host: &str) -> String {
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    lower
        .strip_prefix("www.")
        .map(str::to_owned)
        .unwrap_or(lower)
}

#[must_use]
pub fn site_of_host(host: &str) -> Option<&'static Site> {
    use std::{collections::HashMap, sync::LazyLock};
    static INDEX: LazyLock<HashMap<&str, &Site>> = LazyLock::new(|| {
        ALL_SITES
            .iter()
            .flat_map(|&site| site.domains.iter().map(move |&d| (d, site)))
            .collect()
    });
    let domain = bare(host);
    INDEX
        .get(match domain.as_str() {
            "api.ddownload.com" => "ddownload.com",
            other => other,
        })
        .copied()
}

pub fn all_domains() -> impl Iterator<Item = &'static str> {
    ALL_SITES
        .iter()
        .flat_map(|site| site.domains.iter().copied())
}

#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    Some(match parse(url)? {
        Resource::File(file) => file.site.host,
        Resource::Folder(folder) => folder.site.host,
    })
}

#[must_use]
pub fn same_site(site: &Site, host: &str) -> bool {
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    let mut suffix = lower.as_str();
    loop {
        if let Some(owner) = site_of_host(suffix) {
            return owner.host == site.host;
        }
        let Some((_, parent)) = suffix.split_once('.') else {
            return false;
        };
        suffix = parent;
    }
}

fn file_pattern(site: &Site, rest: &str) -> bool {
    if rest.contains("\\r") || rest.contains("\\n") {
        return false;
    }
    match site.flavor {
        Flavor::Dood => rx!(r"^/(?:d|e)/[a-z0-9]+$").is_match(rest),
        Flavor::Lulustream => rx!(
            r"^/(?:d/[a-z0-9]+|(?:d|e)/[a-z0-9]{12}|embed(?:-|/)[a-z0-9]{12}|[a-z0-9]{12}(?:/[^/]+(?:\.html)?)?)$"
        )
        .is_match(rest),
        _ => rx!(
            r"^/(?:d/[a-z0-9]+|(?:d|e)/[a-z0-9]{12}|embed-[a-z0-9]{12}\.html|[a-z0-9]{12}(?:/[^\r\n]+(?:\.html)?)?)$"
        )
        .is_match(rest),
    }
}

fn url_kind(site: &Site, path: &str) -> Option<(UrlKind, String)> {
    let grab = |re: &crate::hostweb::text::Pattern| {
        re.captures(path)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_owned())
    };
    if site.flavor == Flavor::Dood {
        if let Some(id) = grab(rx!(r"^/d/([a-z0-9]+)$")) {
            return Some((UrlKind::Official, id));
        }
        if let Some(id) = grab(rx!(r"^/e/([a-z0-9]+)$")) {
            return Some((UrlKind::EmbedE, id));
        }
        return None;
    }
    if let Some(short) = grab(rx!(r"/d/([a-z0-9]+)")).filter(|s| s.len() < 12) {
        return Some((UrlKind::Short, short));
    }
    if site.flavor == Flavor::Lulustream
        && let Some(id) = grab(rx!(r"^/embed/([a-z0-9]{12})"))
    {
        return Some((UrlKind::Embed, id));
    }
    let ordered: [(&crate::hostweb::text::Pattern, UrlKind); 5] = [
        (rx!(r"/d/([a-z0-9]{12})"), UrlKind::Official),
        (rx!(r"/file/([a-z0-9]{12})"), UrlKind::File),
        (rx!(r"/embed-([a-z0-9]{12})"), UrlKind::Embed),
        (rx!(r"/e/([a-z0-9]{12})"), UrlKind::EmbedE),
        (rx!(r"/([a-z0-9]{12})"), UrlKind::Normal),
    ];
    ordered
        .into_iter()
        .find_map(|(re, kind)| grab(re).map(|id| (kind, id)))
}

fn origin(url: &Url) -> Option<(&'static Site, String)> {
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let host = url.host_str()?;
    Some((
        site_of_host(host)?,
        host.trim_end_matches('.').to_ascii_lowercase(),
    ))
}

fn folder_pattern(site: &Site, rest: &str) -> bool {
    match site.host {
        "hotlink.cc" | "ex-load.com" => return rx!(r"^/folder/[a-f0-9-]+$").is_match(rest),
        "imgbaron.com" => return rx!(r"^/g/[A-Za-z0-9]+$").is_match(rest),
        "filespace.com" | "spaceforfiles.com" => return rx!(r"^/dir/[a-z0-9]+$").is_match(rest),
        "prefiles.com" => return rx!(r"^/folder/\d+[A-Za-z0-9_-]+$").is_match(rest),
        "file.al" => return rx!(r"^/public/\d+/.+$").is_match(rest),
        "florenfile.com" => return rx!(r"^/f/[a-z0-9]+$").is_match(rest),
        "nelion.me" => return rx!(r"^/go/[a-z0-9]+$").is_match(rest),
        _ if site.java.contains(&"TakefileLink") => {
            return rx!(r"^/folder/[a-f0-9-]+$").is_match(rest);
        }
        _ => (),
    }
    rx!(
        r"^/(?:users/[a-z0-9_\-]+(?:/[^?\r\n]+)?|folder/\d+/[^?\r\n]+|folder/[a-z0-9_\-]{6,12}/[^?\r\n]*|f/[a-z0-9]{32})$"
    )
    .is_match(rest)
}

#[must_use]
pub fn parse(url: &Url) -> Option<Resource> {
    let (site, host) = origin(url)?;
    if url.fragment().is_some() {
        return None;
    }
    let rest = match url.query() {
        Some(q) => format!("{}?{q}", url.path()),
        None => url.path().to_owned(),
    };
    if site.folder_domains.contains(&bare(&host).as_str())
        && url.query().is_none()
        && folder_pattern(site, &rest)
    {
        return Some(Resource::Folder(Folder {
            site,
            host,
            path: url.path().trim_end_matches('/').to_owned(),
        }));
    }
    let (kind, fuid) = if site.flavor == Flavor::Generic {
        routes::file(site, &rest)?
    } else {
        if !file_pattern(site, &rest) {
            return None;
        }
        url_kind(site, url.path())?
    };
    let name = (!site.video())
        .then(|| page::first_owned(rx!(r"^/[a-z0-9]{12}/(.*?)(?:\.html|$)"), url.path()))
        .flatten()
        .and_then(|n| url_name(&n));
    Some(Resource::File(Link {
        site,
        kind,
        fuid,
        name,
        host,
        rest,
    }))
}

#[must_use]
pub fn link(url: &Url) -> Option<Link> {
    match parse(url)? {
        Resource::File(link) => Some(link),
        Resource::Folder(_) => None,
    }
}

#[must_use]
pub fn is_file(url: &Url) -> bool {
    link(url).is_some()
}

#[must_use]
pub fn is_folder(url: &Url) -> bool {
    matches!(parse(url), Some(Resource::Folder(_)))
}

#[must_use]
pub fn is_supported(url: &Url) -> bool {
    parse(url).is_some()
}

fn on(site: &Site, url: &Url) -> bool {
    url.host_str()
        .and_then(site_of_host)
        .is_some_and(|s| s == site)
}

#[must_use]
pub fn is_site_file(site: &Site, url: &Url) -> bool {
    on(site, url) && is_file(url)
}

#[must_use]
pub fn is_site_folder(site: &Site, url: &Url) -> bool {
    on(site, url) && is_folder(url)
}

fn is_dedicated_site(url: &Url) -> bool {
    url.host_str()
        .and_then(site_of_host)
        .is_some_and(|site| SITES.contains(&site))
}

#[must_use]
pub fn is_extra_file(url: &Url) -> bool {
    !is_dedicated_site(url) && is_file(url)
}

#[must_use]
pub fn is_extra_folder(url: &Url) -> bool {
    !is_dedicated_site(url) && is_folder(url)
}

#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    Some(match parse(url)? {
        Resource::File(link) => format!("{}://{}", link.site.host, link.fuid),
        Resource::Folder(folder) => {
            format!(
                "{}://{}",
                folder.site.host,
                folder.path.trim_start_matches('/')
            )
        }
    })
}

impl Link {
    fn base(&self) -> String {
        let domain = bare(&self.host);
        let dead = self.site.dead.contains(&domain.as_str());
        let host = match self.site.host {
            "streamwish.com" => "vibuxer.com".to_owned(),
            "vidhide.com" if dead => "vidhidepro.com".to_owned(),
            "streamsb.com" if domain == "streamsb.com" => "sblanh.com".to_owned(),
            "easybytez.com" => self.site.host.to_owned(),
            _ if self.site.features.contains(&Feature::Image) => self.site.host.to_owned(),
            "ddownload.com" if dead => self.host.replace("ddl.to", self.site.host),
            _ if dead => self.host.replace(&domain, self.site.host),
            _ => self.host.clone(),
        };
        if self.site.features.contains(&Feature::Www) && !host.starts_with("www.") {
            return format!("https://www.{host}");
        }
        format!("https://{host}")
    }

    #[must_use]
    pub fn content(&self) -> Option<Url> {
        let rest = rx!(r"[?&]killcode=[^&#]*").replace_all(&self.rest, "");
        Url::parse(&format!("{}{rest}", self.base())).ok()
    }

    #[must_use]
    pub fn at(&self, path: &str) -> Option<Url> {
        Url::parse(&format!("{}{path}", self.base())).ok()
    }

    #[must_use]
    pub fn fallback_name(&self) -> String {
        let name = self.name.clone().unwrap_or_else(|| self.fuid.clone());
        if self.site.video() && !name.contains('.') {
            format!("{name}.mp4")
        } else {
            name
        }
    }
}

impl Folder {
    #[must_use]
    pub fn url(&self) -> Option<Url> {
        Url::parse(&format!("https://{}{}", self.host, self.path)).ok()
    }
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    match parse(url)? {
        Resource::File(link) => link.content(),
        Resource::Folder(folder) => folder.url(),
    }
}

#[must_use]
pub fn redact(url: &Url) -> String {
    match parse(url) {
        Some(Resource::File(link)) => format!("{}/{}", link.site.host, link.fuid),
        Some(Resource::Folder(folder)) => format!("{}/folder/…", folder.site.host),
        None => "file host link".to_owned(),
    }
}

#[cfg(test)]
mod tape_tests;
#[cfg(test)]
mod tests;
