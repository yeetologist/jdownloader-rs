mod crawl;
mod file;
mod net;
mod page;

pub use crawl::{Crawl, Entry, Failure, collect};
pub use file::{File, Info, check};

use reqwest::Url;
use std::{collections::HashMap, fmt, time::Duration};

pub const DOMAINS: [&str; 2] = ["cyberfile.me", "cyberfile.su"];
pub const HOST: &str = "cyberfile.me";
pub const MAX_CHUNKS: usize = 1;
pub const LOOPBACK_VAR: &str = "JD_CYBERFILE_LOOPBACK_PORT";
const RESERVED: [&str; 6] = ["folder", "shared", "account", "upgrade", "faq", "register"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Missing,
    Private,
    Captcha,
    Password,
    Empty,
    Request,
    RateLimited(u64),
    Unavailable(u64),
    Fatal,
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
            Self::Invalid => f.write_str("Invalid, unexpected or oversized CyberFile response"),
            Self::Missing => f.write_str("CyberFile file or folder not found"),
            Self::Private => f.write_str(
                "CyberFile item is private or needs an account or premium; not downloaded",
            ),
            Self::Captcha => f.write_str("CyberFile requires a CAPTCHA; not solved automatically"),
            Self::Password => {
                f.write_str("CyberFile password required or wrong; enter it when asked")
            }
            Self::Empty => f.write_str("CyberFile folder is empty"),
            Self::Request => f.write_str("CyberFile request failed"),
            Self::RateLimited(s) => write!(f, "CyberFile limit reached; retry in {s} s"),
            Self::Unavailable(s) => {
                write!(
                    f,
                    "CyberFile file is temporarily unavailable; retry in {s} s"
                )
            }
            Self::Fatal => f.write_str("CyberFile returned an error page"),
            Self::Unsupported => f.write_str("CyberFile page layout is not supported"),
            Self::Limit => {
                f.write_str("CyberFile folder exceeds depth, folder, page or file bounds")
            }
            Self::Page => f.write_str("Use grab --expand on CyberFile folder or shared links"),
            Self::Cancelled => f.write_str("CyberFile request cancelled"),
            Self::Partial(n) => write!(f, "CyberFile collection partially failed ({n} folders)"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Clone, PartialEq, Eq)]
pub struct Password(String, Option<usize>);

impl Password {
    #[must_use]
    pub fn new(plain: &str) -> Option<Self> {
        (!plain.is_empty() && plain.len() <= 1024).then(|| Self(plain.to_owned(), None))
    }

    #[must_use]
    pub const fn origin(&self) -> Option<usize> {
        self.1
    }

    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(..)")
    }
}

#[derive(Clone, Default)]
pub struct Passwords(HashMap<String, Password>);

impl fmt::Debug for Passwords {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Passwords({} scoped)", self.0.len())
    }
}

impl Passwords {
    pub fn insert(&mut self, url: &Url, password: Password) -> bool {
        let Some(key) = scope(url) else {
            return false;
        };
        self.0.insert(key, password);
        true
    }

    #[must_use]
    pub fn get(&self, url: &Url) -> Option<&Password> {
        scope(url).and_then(|key| self.0.get(&key))
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn read_lines(reader: impl std::io::BufRead) -> std::io::Result<Self> {
        let mut book = Self::default();
        for (index, line) in reader.lines().take(4096).enumerate() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            let value: serde_json::Value = serde_json::from_str(&line)
                .map_err(|_| std::io::Error::other("invalid password line"))?;
            let url = value["url"].as_str().and_then(|u| Url::parse(u).ok());
            let password = value["password"]
                .as_str()
                .and_then(Password::new)
                .map(|p| Password(p.0, Some(index)));
            match (url, password) {
                (Some(url), Some(password)) if scope(&url).is_some() => {
                    book.insert(&url, password);
                }
                _ => return Err(std::io::Error::other("invalid password line")),
            }
        }
        Ok(book)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resource {
    File {
        id: String,
        name: Option<String>,
    },
    Folder(String),
    Shared(String),
    Legacy {
        id: String,
        slug: Option<String>,
        sharekey: Option<String>,
    },
}

fn known_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    let bare = lower.strip_prefix("www.").unwrap_or(&lower);
    DOMAINS.contains(&bare)
}

#[must_use]
pub fn media_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    DOMAINS.iter().any(|d| {
        lower == *d
            || lower
                .strip_suffix(d)
                .is_some_and(|p| p.ends_with('.') && p.len() > 1)
    })
}

fn alnum(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn token(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn reserved(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    RESERVED.iter().any(|r| lower.starts_with(r))
}

fn origin_ok(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.host_str().is_some_and(known_host)
}

#[must_use]
pub fn parse(url: &Url) -> Option<Resource> {
    if !origin_ok(url) {
        return None;
    }
    let segments: Vec<&str> = url.path().strip_prefix('/')?.split('/').collect();
    let plain = url.query().is_none() && url.fragment().is_none();
    match segments.as_slice() {
        ["folder", id] if plain && id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) => {
            if id.bytes().all(|b| b.is_ascii_digit()) {
                legacy(url, id, &[])
            } else {
                Some(Resource::Folder((*id).to_owned()))
            }
        }
        ["folder", id, rest @ ..] if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) => {
            legacy(url, id, rest)
        }
        ["shared", id] if plain && token(id) => Some(Resource::Shared((*id).to_owned())),
        [id] if plain && alnum(id) && !reserved(id) => Some(Resource::File {
            id: (*id).to_owned(),
            name: None,
        }),
        [id, name] if alnum(id) && !reserved(id) && !name.is_empty() => Some(Resource::File {
            id: (*id).to_owned(),
            name: page::url_name(name),
        }),
        _ => None,
    }
}

fn legacy(url: &Url, id: &str, rest: &[&str]) -> Option<Resource> {
    if url.fragment().is_some() || rest.iter().any(|s| s.is_empty()) {
        return None;
    }
    let sharekey = match url.query() {
        None => None,
        Some(q) => Some(q.strip_prefix("sharekey=").filter(|k| token(k))?.to_owned()),
    };
    Some(Resource::Legacy {
        id: id.to_owned(),
        slug: (!rest.is_empty()).then(|| rest.join("/")),
        sharekey,
    })
}

#[must_use]
pub fn is_file(url: &Url) -> bool {
    matches!(parse(url), Some(Resource::File { .. }))
}

#[must_use]
pub fn is_collection(url: &Url) -> bool {
    matches!(
        parse(url),
        Some(Resource::Folder(_) | Resource::Shared(_) | Resource::Legacy { .. })
    )
}

#[must_use]
pub fn is_supported(url: &Url) -> bool {
    parse(url).is_some()
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    let text = match parse(url)? {
        Resource::File { id, .. } => {
            let mut out = Url::parse(&format!("https://{HOST}/")).ok()?;
            let mut segments = url.path_segments()?;
            let _ = segments.next();
            match segments.next() {
                Some(name) => out.set_path(&format!("/{id}/{name}")),
                None => out.set_path(&format!("/{id}")),
            }
            return Some(out);
        }
        Resource::Folder(hash) => format!("https://{HOST}/folder/{hash}"),
        Resource::Shared(id) => format!("https://{HOST}/shared/{id}"),
        Resource::Legacy { id, slug, sharekey } => {
            let mut s = format!("https://{HOST}/folder/{id}");
            if let Some(slug) = slug {
                s.push('/');
                s.push_str(&slug);
            }
            if let Some(key) = sharekey {
                s.push_str("?sharekey=");
                s.push_str(&key);
            }
            s
        }
    };
    Url::parse(&text).ok()
}

#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    scope(url)
}

fn scope(url: &Url) -> Option<String> {
    Some(match parse(url)? {
        Resource::File { id, .. } => format!("{HOST}://{id}"),
        Resource::Folder(hash) => format!("{HOST}://folder/{}", hash.to_ascii_lowercase()),
        Resource::Shared(id) => format!("{HOST}://shared/{id}"),
        Resource::Legacy { id, .. } => format!("{HOST}://folder/{id}"),
    })
}

#[must_use]
pub fn redact(url: &Url) -> String {
    match parse(url) {
        Some(Resource::File { id, .. }) => format!("{HOST}/{id}"),
        Some(Resource::Folder(_) | Resource::Legacy { .. }) => format!("{HOST}/folder/…"),
        Some(Resource::Shared(_)) => format!("{HOST}/shared/…"),
        None => "cyberfile link".to_owned(),
    }
}

#[cfg(test)]
mod tests;
