use crate::Error;
use http::StatusCode;
use jd_download::{
    backoff, catalog::State, checkpoint::JobId, contentrange, destination, integrity, probe,
    providers::Restriction, rangeget, reconcile, segments,
};
use std::{
    fmt, fs,
    io::{self, ErrorKind, Read, Write},
    path::Path,
    str::FromStr,
    time::SystemTime,
};

pub(crate) fn provider_error(error: &io::Error) -> Option<Error> {
    let inner = error.get_ref()?;
    if let Some(e) = inner.downcast_ref::<jd_download::cyberfile::Error>() {
        return Some((*e).into());
    }
    if let Some(e) = inner.downcast_ref::<jd_download::xfs::Error>() {
        return Some((*e).into());
    }
    if let Some(e) = inner.downcast_ref::<jd_download::kvs::Error>() {
        return Some((*e).into());
    }
    if let Some(e) = inner.downcast_ref::<jd_download::streamcash::Error>() {
        return Some((*e).into());
    }
    if let Some(e) = inner.downcast_ref::<jd_download::googledrive::Error>() {
        return Some((*e).into());
    }
    if let Some(e) = inner.downcast_ref::<jd_download::mediafire::Error>() {
        return Some((*e).into());
    }
    if let Some(e) = inner.downcast_ref::<jd_download::k2s::Error>() {
        return Some((*e).into());
    }
    if let Some(e) = inner.downcast_ref::<jd_download::turbobit::Error>() {
        return Some((*e).into());
    }
    if let Some(e) = inner.downcast_ref::<jd_download::rapidgator::Error>() {
        return Some((*e).into());
    }
    if let Some(e) = inner.downcast_ref::<jd_download::templates::Error>() {
        return Some((*e).into());
    }
    if let Some(e) = inner.downcast_ref::<jd_download::hosts::Error>() {
        return Some((*e).into());
    }
    if let Some(e) = inner.downcast_ref::<jd_download::crawl::Error>() {
        return Some((*e).into());
    }
    None
}

pub const FILE: &str = "diagnostics.log";
pub const LIMIT: usize = 512;
const VERSION: &str = "v1";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Category {
    None,
    Network,
    NotFound,
    Denied,
    RateLimited,
    Server,
    Http,
    Integrity,
    Changed,
    Storage,
    Destination,
    Link,
    Interrupted,
    Cancelled,
    Captcha,
    Password,
    Account,
    Unknown,
}

const CATEGORIES: [(Category, &str, &str); 18] = [
    (Category::None, "none", "No action needed"),
    (
        Category::Network,
        "network",
        "Check the connection or proxy, then resume",
    ),
    (
        Category::NotFound,
        "not-found",
        "The file is gone; find a new link and add it again",
    ),
    (
        Category::Denied,
        "denied",
        "Access was refused; refresh the source page or account, then resume",
    ),
    (
        Category::RateLimited,
        "rate-limited",
        "The server is limiting requests; wait, then resume",
    ),
    (
        Category::Server,
        "server",
        "The server failed; resume later",
    ),
    (
        Category::Http,
        "http",
        "The server sent an unexpected response; resume or re-add the link",
    ),
    (
        Category::Integrity,
        "integrity",
        "Downloaded data failed verification; check the checksum and resume",
    ),
    (
        Category::Changed,
        "changed",
        "The file changed on the server; cancel, forget and add it again",
    ),
    (
        Category::Storage,
        "storage",
        "Check free space and permissions of the download folder, then resume",
    ),
    (
        Category::Destination,
        "destination",
        "The output exists or is invalid; choose another output",
    ),
    (
        Category::Link,
        "link",
        "The link is not a supported HTTP or HTTPS URL; add a valid link",
    ),
    (
        Category::Interrupted,
        "interrupted",
        "A previous run stopped unexpectedly; resume to retry",
    ),
    (
        Category::Cancelled,
        "cancelled",
        "Stopped on request; resume to continue",
    ),
    (
        Category::Captcha,
        "captcha",
        "The site requires a CAPTCHA; open the link in a browser, then resume later",
    ),
    (
        Category::Password,
        "password",
        "The share is password protected; set the password, then resume",
    ),
    (
        Category::Account,
        "account",
        "The site requires an account or premium access for this file",
    ),
    (
        Category::Unknown,
        "unknown",
        "Resume to retry; report the job if it keeps failing",
    ),
];

impl Category {
    fn row(self) -> (&'static str, &'static str) {
        CATEGORIES
            .iter()
            .find(|(c, _, _)| *c == self)
            .map_or(("unknown", ""), |(_, name, action)| (name, action))
    }

    pub fn action(self) -> &'static str {
        self.row().1
    }
}

impl fmt::Display for Category {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.row().0)
    }
}

impl FromStr for Category {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        CATEGORIES
            .iter()
            .find(|(_, name, _)| *name == s)
            .map(|(c, _, _)| *c)
            .ok_or(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Failure {
    pub category: Category,
    pub detail: String,
}

impl Failure {
    fn new(category: Category, detail: impl Into<String>) -> Self {
        Self {
            category,
            detail: detail.into(),
        }
    }

    fn status(status: StatusCode) -> Self {
        let category = match status.as_u16() {
            404 | 410 => Category::NotFound,
            401 | 403 | 407 => Category::Denied,
            429 => Category::RateLimited,
            500..=599 => Category::Server,
            _ => Category::Http,
        };
        Self::new(category, format!("http-{}", status.as_u16()))
    }

    fn kind(kind: ErrorKind) -> Self {
        let category = match kind {
            ErrorKind::ConnectionRefused
            | ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::NotConnected
            | ErrorKind::AddrNotAvailable
            | ErrorKind::BrokenPipe
            | ErrorKind::TimedOut
            | ErrorKind::UnexpectedEof
            | ErrorKind::HostUnreachable
            | ErrorKind::NetworkUnreachable
            | ErrorKind::NetworkDown => Category::Network,
            ErrorKind::Interrupted => Category::Cancelled,
            ErrorKind::NotFound
            | ErrorKind::PermissionDenied
            | ErrorKind::AlreadyExists
            | ErrorKind::StorageFull
            | ErrorKind::QuotaExceeded
            | ErrorKind::ReadOnlyFilesystem
            | ErrorKind::FileTooLarge
            | ErrorKind::NotADirectory
            | ErrorKind::IsADirectory
            | ErrorKind::DirectoryNotEmpty => Category::Storage,
            _ => Category::Unknown,
        };
        Self::new(category, format!("io-{kind:?}"))
    }

    fn io(error: &io::Error) -> Self {
        match error
            .get_ref()
            .and_then(|e| e.downcast_ref::<backoff::Error>())
        {
            Some(backoff::Error::Transport(kind)) => {
                Self::new(Category::Network, format!("io-{kind:?}"))
            }
            Some(backoff::Error::Cancelled) => Self::new(Category::Cancelled, "-"),
            Some(backoff::Error::Policy(_)) => Self::new(Category::Network, "retry"),
            None => provider_error(error)
                .as_ref()
                .map_or_else(|| Self::kind(error.kind()), Self::classify),
        }
    }

    fn cyberfile(error: jd_download::cyberfile::Error) -> Self {
        use jd_download::cyberfile::Error as Cyberfile;
        match error {
            Cyberfile::Request | Cyberfile::Unavailable(_) => Self::new(Category::Network, "-"),
            Cyberfile::RateLimited(_) => Self::new(Category::RateLimited, "-"),
            Cyberfile::Captcha => Self::new(Category::Captcha, "-"),
            Cyberfile::Password => Self::new(Category::Password, "-"),
            Cyberfile::Private => Self::new(Category::Account, "-"),
            Cyberfile::Missing => Self::new(Category::NotFound, "removed"),
            Cyberfile::Cancelled => Self::new(Category::Cancelled, "-"),
            Cyberfile::Fatal => Self::new(Category::Http, "html"),
            Cyberfile::Invalid
            | Cyberfile::Empty
            | Cyberfile::Unsupported
            | Cyberfile::Limit
            | Cyberfile::Page
            | Cyberfile::Partial(_) => Self::new(Category::Link, "-"),
        }
    }

    fn kvs(error: jd_download::kvs::Error) -> Self {
        use jd_download::kvs::Error as Kvs;
        match error {
            Kvs::Missing => Self::new(Category::NotFound, "removed"),
            Kvs::Private => Self::new(Category::Denied, "-"),
            Kvs::Captcha => Self::new(Category::Captcha, "-"),
            Kvs::Request | Kvs::Unavailable(_) => Self::new(Category::Network, "-"),
            Kvs::Cancelled => Self::new(Category::Cancelled, "-"),
            Kvs::Invalid | Kvs::Unsupported => Self::new(Category::Link, "-"),
        }
    }

    fn templates(error: jd_download::templates::Error) -> Self {
        use jd_download::templates::Error as Tm;
        match error {
            Tm::Missing => Self::new(Category::NotFound, "removed"),
            Tm::Private => Self::new(Category::Denied, "-"),
            Tm::Captcha => Self::new(Category::Captcha, "-"),
            Tm::Request | Tm::Unavailable(_) => Self::new(Category::Network, "-"),
            Tm::Cancelled => Self::new(Category::Cancelled, "-"),
            Tm::Invalid | Tm::Unsupported => Self::new(Category::Link, "-"),
        }
    }

    fn crawl(error: jd_download::crawl::Error) -> Self {
        use jd_download::crawl::Error as Cr;
        match error {
            Cr::NotFound => Self::new(Category::NotFound, "removed"),
            Cr::PasswordRequired => Self::new(Category::Password, "-"),
            Cr::Restricted => Self::new(Category::Denied, "-"),
            Cr::AccountRequired => Self::new(Category::Account, "-"),
            Cr::CaptchaRequired => Self::new(Category::Captcha, "-"),
            Cr::RateLimited(_) => Self::new(Category::RateLimited, "-"),
            Cr::Network | Cr::Io => Self::new(Category::Network, "-"),
            Cr::Protocol => Self::new(Category::Http, "html"),
            Cr::Cancelled => Self::new(Category::Cancelled, "-"),
            Cr::InvalidUrl | Cr::Empty | Cr::Unsupported => Self::new(Category::Link, "-"),
        }
    }

    fn hosts(error: jd_download::hosts::Error) -> Self {
        use jd_download::hosts::Error as Ho;
        match error {
            Ho::Missing => Self::new(Category::NotFound, "removed"),
            Ho::Password => Self::new(Category::Password, "-"),
            Ho::Private => Self::new(Category::Denied, "-"),
            Ho::Account | Ho::Premium => Self::new(Category::Account, "-"),
            Ho::Captcha => Self::new(Category::Captcha, "-"),
            Ho::RateLimited(_) => Self::new(Category::RateLimited, "-"),
            Ho::Request | Ho::Unavailable(_) => Self::new(Category::Network, "-"),
            Ho::Cancelled => Self::new(Category::Cancelled, "-"),
            Ho::Invalid | Ho::Unsupported => Self::new(Category::Link, "-"),
        }
    }

    fn streamcash(error: jd_download::streamcash::Error) -> Self {
        use jd_download::streamcash::Error as Sc;
        match error {
            Sc::Missing => Self::new(Category::NotFound, "removed"),
            Sc::Captcha => Self::new(Category::Captcha, "-"),
            Sc::Request | Sc::Unavailable(_) => Self::new(Category::Network, "-"),
            Sc::Cancelled => Self::new(Category::Cancelled, "-"),
            Sc::Invalid | Sc::Unsupported => Self::new(Category::Link, "-"),
        }
    }

    fn xfs(error: jd_download::xfs::Error) -> Self {
        use jd_download::xfs::Error as Xfs;
        match error {
            Xfs::Request | Xfs::Unavailable(_) => Self::new(Category::Network, "-"),
            Xfs::RateLimited(_) => Self::new(Category::RateLimited, "-"),
            Xfs::Captcha => Self::new(Category::Captcha, "-"),
            Xfs::Password => Self::new(Category::Password, "-"),
            Xfs::Premium | Xfs::Account => Self::new(Category::Account, "-"),
            Xfs::Missing => Self::new(Category::NotFound, "removed"),
            Xfs::Refused => Self::new(Category::Denied, "-"),
            Xfs::Cancelled => Self::new(Category::Cancelled, "-"),
            Xfs::Invalid
            | Xfs::Empty
            | Xfs::Unsupported
            | Xfs::Limit
            | Xfs::Page
            | Xfs::Partial(_) => Self::new(Category::Link, "-"),
        }
    }

    fn googledrive(error: jd_download::googledrive::Error) -> Self {
        use jd_download::googledrive::Error as Drive;
        match error {
            Drive::Request => Self::new(Category::Network, "-"),
            Drive::Quota(_) | Drive::RateLimited(_) => Self::new(Category::RateLimited, "-"),
            Drive::Captcha => Self::new(Category::Captcha, "-"),
            Drive::Private | Drive::Restricted => Self::new(Category::Account, "-"),
            Drive::Missing => Self::new(Category::NotFound, "removed"),
            Drive::Infected => Self::new(Category::Denied, "infected"),
            Drive::Cancelled => Self::new(Category::Cancelled, "-"),
            Drive::Fatal => Self::new(Category::Http, "html"),
            Drive::Invalid | Drive::Empty | Drive::Limit | Drive::Page => {
                Self::new(Category::Link, "-")
            }
        }
    }

    fn mediafire(error: jd_download::mediafire::Error) -> Self {
        use jd_download::mediafire::Error as Mediafire;
        match error {
            Mediafire::Request | Mediafire::Unavailable(_) => Self::new(Category::Network, "-"),
            Mediafire::RateLimited(_) => Self::new(Category::RateLimited, "-"),
            Mediafire::Captcha => Self::new(Category::Captcha, "-"),
            Mediafire::Password => Self::new(Category::Password, "-"),
            Mediafire::Private | Mediafire::AccountRestriction => Self::new(Category::Account, "-"),
            Mediafire::Missing => Self::new(Category::NotFound, "removed"),
            Mediafire::Malware => Self::new(Category::Denied, "malware"),
            Mediafire::Cancelled => Self::new(Category::Cancelled, "-"),
            Mediafire::Fatal => Self::new(Category::Http, "html"),
            Mediafire::Invalid | Mediafire::Empty | Mediafire::Limit | Mediafire::Page => {
                Self::new(Category::Link, "-")
            }
        }
    }

    fn k2s(error: jd_download::k2s::Error) -> Self {
        use jd_download::k2s::Error as K2s;
        match error {
            K2s::Request | K2s::Unavailable(_) => Self::new(Category::Network, "-"),
            K2s::RateLimited(_) => Self::new(Category::RateLimited, "-"),
            K2s::Captcha => Self::new(Category::Captcha, "-"),
            K2s::Premium => Self::new(Category::Account, "premium"),
            K2s::Private => Self::new(Category::Denied, "private"),
            K2s::Missing => Self::new(Category::NotFound, "removed"),
            K2s::Cancelled => Self::new(Category::Cancelled, "-"),
            K2s::Fatal => Self::new(Category::Http, "html"),
            K2s::Invalid | K2s::Empty | K2s::Limit | K2s::Page | K2s::Partial(_) => {
                Self::new(Category::Link, "-")
            }
        }
    }

    fn turbobit(error: jd_download::turbobit::Error) -> Self {
        use jd_download::turbobit::Error as Turbobit;
        match error {
            Turbobit::Request | Turbobit::Unavailable(_) => Self::new(Category::Network, "-"),
            Turbobit::RateLimited(_) => Self::new(Category::RateLimited, "-"),
            Turbobit::Captcha => Self::new(Category::Captcha, "-"),
            Turbobit::Premium => Self::new(Category::Account, "premium"),
            Turbobit::Missing => Self::new(Category::NotFound, "removed"),
            Turbobit::Cancelled => Self::new(Category::Cancelled, "-"),
            Turbobit::Fatal => Self::new(Category::Http, "html"),
            Turbobit::Invalid
            | Turbobit::Empty
            | Turbobit::Limit
            | Turbobit::Page
            | Turbobit::Partial(_) => Self::new(Category::Link, "-"),
        }
    }

    fn rapidgator(error: jd_download::rapidgator::Error) -> Self {
        use jd_download::rapidgator::Error as Rapidgator;
        match error {
            Rapidgator::Request | Rapidgator::Unavailable(_) | Rapidgator::RangeRejected => {
                Self::new(Category::Network, "-")
            }
            Rapidgator::RateLimited(_) => Self::new(Category::RateLimited, "-"),
            Rapidgator::Captcha => Self::new(Category::Captcha, "-"),
            Rapidgator::Password => Self::new(Category::Password, "-"),
            Rapidgator::AccountRequired | Rapidgator::PremiumOnly => {
                Self::new(Category::Account, "-")
            }
            Rapidgator::Missing => Self::new(Category::NotFound, "removed"),
            Rapidgator::Cancelled => Self::new(Category::Cancelled, "-"),
            Rapidgator::Fatal | Rapidgator::Page => Self::new(Category::Http, "html"),
            Rapidgator::Invalid | Rapidgator::Unsupported => Self::new(Category::Link, "-"),
        }
    }

    fn range(error: &contentrange::Error) -> Self {
        match error {
            contentrange::Error::Status(status) => Self::status(*status),
            _ => Self::new(Category::Http, "range"),
        }
    }

    fn integrity(error: &integrity::Error) -> Self {
        match error {
            integrity::Error::Read { source, .. } | integrity::Error::Flush(source) => {
                Self::io(source)
            }
            integrity::Error::Mismatch { .. } => Self::new(Category::Integrity, "sha256"),
            _ => Self::new(Category::Integrity, "length"),
        }
    }

    pub fn classify(error: &Error) -> Self {
        match error {
            Error::Status(status) => Self::status(*status),
            Error::Get(kind) => Self::new(Category::Network, format!("io-{kind:?}")),
            Error::PageRequest(e) | Error::Io(e) => Self::io(e),
            Error::Cyberfile(e) => Self::cyberfile(*e),
            Error::Xfs(e) => Self::xfs(*e),
            Error::Kvs(e) => Self::kvs(*e),
            Error::Streamcash(e) => Self::streamcash(*e),
            Error::Templates(e) => Self::templates(*e),
            Error::Hosts(e) => Self::hosts(*e),
            Error::Crawl(e) => Self::crawl(*e),
            Error::GoogleDrive(e) => Self::googledrive(*e),
            Error::Mediafire(e) => Self::mediafire(*e),
            Error::K2s(e) => Self::k2s(*e),
            Error::Turbobit(e) => Self::turbobit(*e),
            Error::Rapidgator(e) => Self::rapidgator(*e),
            Error::GoFile(
                jd_download::gofile::Error::Request
                | jd_download::gofile::Error::RateLimited
                | jd_download::gofile::Error::Throttled(_),
            )
            | Error::Pixeldrain(
                jd_download::pixeldrain::Error::Request
                | jd_download::pixeldrain::Error::RateLimited
                | jd_download::pixeldrain::Error::Blocked,
            )
            | Error::Filester(
                jd_download::filester::Error::Request
                | jd_download::filester::Error::RateLimited
                | jd_download::filester::Error::Unavailable,
            ) => Self::new(Category::Network, "-"),
            Error::Pixeldrain(jd_download::pixeldrain::Error::CaptchaRequired) => {
                Self::new(Category::Captcha, "-")
            }
            Error::GoFile(jd_download::gofile::Error::Password)
            | Error::Filester(jd_download::filester::Error::Password) => {
                Self::new(Category::Password, "-")
            }
            Error::GoFile(jd_download::gofile::Error::Restricted) => {
                Self::new(Category::Account, "-")
            }
            Error::GoFile(jd_download::gofile::Error::Missing)
            | Error::Pixeldrain(jd_download::pixeldrain::Error::Missing)
            | Error::Filester(jd_download::filester::Error::Missing) => {
                Self::new(Category::NotFound, "removed")
            }
            Error::GoFile(_)
            | Error::Pixeldrain(_)
            | Error::Filester(_)
            | Error::Url
            | Error::Command(_) => Self::new(Category::Link, "-"),
            Error::Path | Error::Destination(destination::Error::InvalidName(_)) => {
                Self::new(Category::Destination, "name")
            }
            Error::Destination(destination::Error::Occupied { .. }) => {
                Self::new(Category::Destination, "occupied")
            }
            Error::Exists(_) => Self::new(Category::Destination, "exists"),
            Error::Skipped(_) => Self::new(Category::Destination, "skipped"),
            Error::Destination(destination::Error::Replaced(_)) => {
                Self::new(Category::Destination, "replaced")
            }
            Error::Destination(_) => Self::new(Category::Storage, "-"),
            Error::Integrity(e) => Self::integrity(e),
            Error::Expected(e) => {
                Self::new(Category::Integrity, format!("{:?}", e.kind).to_lowercase())
            }
            Error::Size => Self::new(Category::Integrity, "length"),
            Error::WebPage => Self::new(Category::Http, "page"),
            Error::Probe(e) => Self::probe(e),
            Error::Range(e) => Self::rangeget(e),
            Error::Segments(e) => Self::segments(e),
            Error::Recovery(e) => Self::recovery(e),
            _ => Self::new(Category::Unknown, "-"),
        }
    }

    fn probe(error: &probe::Error) -> Self {
        match error {
            probe::Error::UnexpectedStatus(status) => Self::status(*status),
            probe::Error::Range(e) => Self::range(e),
            probe::Error::Fetch | probe::Error::Transfer => Self::new(Category::Network, "-"),
            probe::Error::Cancelled => Self::new(Category::Cancelled, "-"),
            probe::Error::Changed | probe::Error::Validator(_) => Self::new(Category::Changed, "-"),
            probe::Error::Integrity => Self::new(Category::Integrity, "-"),
            probe::Error::State(kind) => Self::new(Category::Storage, format!("io-{kind:?}")),
        }
    }

    fn rangeget(error: &rangeget::Error) -> Self {
        match error {
            rangeget::Error::Fetch | rangeget::Error::Transfer => Self::new(Category::Network, "-"),
            rangeget::Error::Cancelled => Self::new(Category::Cancelled, "-"),
            rangeget::Error::Changed => Self::new(Category::Changed, "-"),
            rangeget::Error::Integrity => Self::new(Category::Integrity, "-"),
            rangeget::Error::State(kind) => Self::new(Category::Storage, format!("io-{kind:?}")),
            _ => Self::new(Category::Storage, "-"),
        }
    }

    fn segments(error: &segments::Error) -> Self {
        match error {
            segments::Error::Fetch(kind) | segments::Error::Read(kind) => {
                Self::new(Category::Network, format!("io-{kind:?}"))
            }
            segments::Error::Request | segments::Error::Worker => Self::new(Category::Network, "-"),
            segments::Error::Range(e) => Self::range(e),
            segments::Error::Cancelled => Self::new(Category::Cancelled, "-"),
            segments::Error::Restart | segments::Error::Validator(_) => {
                Self::new(Category::Changed, "-")
            }
            segments::Error::Integrity => Self::new(Category::Integrity, "-"),
            segments::Error::State(kind) => Self::new(Category::Storage, format!("io-{kind:?}")),
            _ => Self::new(Category::Storage, "-"),
        }
    }

    fn recovery(error: &reconcile::Error) -> Self {
        match error {
            reconcile::Error::Io(kind) => Self::new(Category::Storage, format!("io-{kind:?}")),
            reconcile::Error::Mismatch => Self::new(Category::Integrity, "sha256"),
            reconcile::Error::Cancelled => Self::new(Category::Cancelled, "-"),
            _ => Self::new(Category::Interrupted, "-"),
        }
    }
}

#[must_use]
pub fn detection(error: &Error) -> Option<jd_download::providers::Detection> {
    use jd_download::providers::{Detection, DetectionKind};
    let kind = match error {
        Error::GoFile(jd_download::gofile::Error::Throttled(wait)) => {
            return Some(
                Detection::new(DetectionKind::RateLimited, error.to_string())
                    .with_retry_after(Some(wait.as_secs())),
            );
        }
        Error::Crawl(jd_download::crawl::Error::RateLimited(wait)) => {
            return Some(
                Detection::new(DetectionKind::RateLimited, error.to_string())
                    .with_retry_after(wait.map(|d| d.as_secs())),
            );
        }
        Error::GoogleDrive(
            jd_download::googledrive::Error::Quota(secs)
            | jd_download::googledrive::Error::RateLimited(secs),
        )
        | Error::Mediafire(jd_download::mediafire::Error::RateLimited(secs))
        | Error::Rapidgator(jd_download::rapidgator::Error::RateLimited(secs))
        | Error::Cyberfile(jd_download::cyberfile::Error::RateLimited(secs))
        | Error::Xfs(jd_download::xfs::Error::RateLimited(secs))
        | Error::K2s(jd_download::k2s::Error::RateLimited(secs))
        | Error::Turbobit(jd_download::turbobit::Error::RateLimited(secs))
        | Error::Hosts(jd_download::hosts::Error::RateLimited(secs)) => {
            return Some(
                Detection::new(DetectionKind::RateLimited, error.to_string())
                    .with_retry_after(Some(*secs)),
            );
        }
        Error::Xfs(jd_download::xfs::Error::Captcha)
        | Error::Streamcash(jd_download::streamcash::Error::Captcha)
        | Error::Rapidgator(jd_download::rapidgator::Error::Captcha)
        | Error::GoogleDrive(jd_download::googledrive::Error::Captcha)
        | Error::Mediafire(jd_download::mediafire::Error::Captcha)
        | Error::Cyberfile(jd_download::cyberfile::Error::Captcha)
        | Error::K2s(jd_download::k2s::Error::Captcha)
        | Error::Turbobit(jd_download::turbobit::Error::Captcha)
        | Error::Templates(jd_download::templates::Error::Captcha)
        | Error::Hosts(jd_download::hosts::Error::Captcha)
        | Error::Crawl(jd_download::crawl::Error::CaptchaRequired) => DetectionKind::PageChallenge,
        _ => DetectionKind::from_restriction(restriction(error)?),
    };
    Some(Detection::new(kind, error.to_string()))
}

pub fn restriction(error: &Error) -> Option<Restriction> {
    use jd_download::{
        crawl, cyberfile, filester, gofile, googledrive, hosts, k2s, kvs, mediafire, pixeldrain,
        rapidgator, streamcash, templates, turbobit, xfs,
    };
    let typed = match error {
        Error::GoFile(gofile::Error::RateLimited | gofile::Error::Throttled(_))
        | Error::Pixeldrain(pixeldrain::Error::RateLimited)
        | Error::Filester(filester::Error::RateLimited)
        | Error::GoogleDrive(googledrive::Error::Quota(_) | googledrive::Error::RateLimited(_))
        | Error::Mediafire(mediafire::Error::RateLimited(_))
        | Error::Rapidgator(rapidgator::Error::RateLimited(_))
        | Error::Hosts(hosts::Error::RateLimited(_))
        | Error::Crawl(crawl::Error::RateLimited(_)) => Some(Restriction::RateLimited),
        Error::Pixeldrain(pixeldrain::Error::Blocked)
        | Error::Filester(filester::Error::Unavailable)
        | Error::Cyberfile(cyberfile::Error::Unavailable(_))
        | Error::Xfs(xfs::Error::Unavailable(_))
        | Error::Kvs(kvs::Error::Unavailable(_))
        | Error::Streamcash(streamcash::Error::Unavailable(_))
        | Error::Templates(templates::Error::Unavailable(_))
        | Error::Hosts(hosts::Error::Unavailable(_))
        | Error::Mediafire(mediafire::Error::Unavailable(_) | mediafire::Error::Malware)
        | Error::GoogleDrive(googledrive::Error::Infected)
        | Error::K2s(k2s::Error::Unavailable(_))
        | Error::Turbobit(turbobit::Error::Unavailable(_))
        | Error::Rapidgator(rapidgator::Error::Unavailable(_) | rapidgator::Error::RangeRejected) => {
            Some(Restriction::Unavailable)
        }
        Error::Cyberfile(cyberfile::Error::Private)
        | Error::Kvs(kvs::Error::Private)
        | Error::GoogleDrive(googledrive::Error::Private | googledrive::Error::Restricted)
        | Error::Mediafire(mediafire::Error::Private)
        | Error::K2s(k2s::Error::Private)
        | Error::Templates(templates::Error::Private)
        | Error::Hosts(hosts::Error::Private)
        | Error::Crawl(crawl::Error::Restricted) => Some(Restriction::Private),
        Error::Cyberfile(cyberfile::Error::Unsupported)
        | Error::GoogleDrive(googledrive::Error::Limit)
        | Error::Mediafire(mediafire::Error::Limit)
        | Error::K2s(k2s::Error::Limit)
        | Error::Turbobit(turbobit::Error::Limit)
        | Error::Xfs(xfs::Error::Unsupported | xfs::Error::Refused | xfs::Error::Limit)
        | Error::Kvs(kvs::Error::Unsupported)
        | Error::Streamcash(streamcash::Error::Unsupported)
        | Error::Rapidgator(rapidgator::Error::Unsupported)
        | Error::Templates(templates::Error::Unsupported)
        | Error::Hosts(hosts::Error::Unsupported)
        | Error::Crawl(crawl::Error::Unsupported) => Some(Restriction::Unsupported),
        Error::Xfs(xfs::Error::Premium)
        | Error::K2s(k2s::Error::Premium)
        | Error::Turbobit(turbobit::Error::Premium)
        | Error::Rapidgator(rapidgator::Error::PremiumOnly)
        | Error::Hosts(hosts::Error::Premium) => Some(Restriction::Premium),
        Error::Rapidgator(rapidgator::Error::AccountRequired)
        | Error::Mediafire(mediafire::Error::AccountRestriction)
        | Error::Hosts(hosts::Error::Account)
        | Error::Crawl(crawl::Error::AccountRequired) => Some(Restriction::Account),
        _ => None,
    };
    typed.or_else(|| match Failure::classify(error).category {
        Category::Password => Some(Restriction::Password),
        Category::Captcha => Some(Restriction::Captcha),
        Category::Account => Some(Restriction::Account),
        Category::RateLimited => Some(Restriction::RateLimited),
        Category::NotFound => Some(Restriction::Removed),
        Category::Denied => Some(Restriction::Private),
        _ => None,
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Record {
    pub job: u64,
    pub attempt: u64,
    pub time: u64,
    pub state: State,
    pub failure: Failure,
}

fn state_name(state: State) -> String {
    format!("{state:?}")
}

fn parse_state(text: &str) -> Option<State> {
    [
        State::Queued,
        State::Running,
        State::Paused,
        State::Completed,
        State::Failed,
        State::Cancelled,
    ]
    .into_iter()
    .find(|state| state_name(*state) == text)
}

fn safe(detail: &str) -> bool {
    !detail.is_empty()
        && detail.len() <= 40
        && detail
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

impl Record {
    fn line(&self) -> String {
        let detail = if safe(&self.failure.detail) {
            self.failure.detail.as_str()
        } else {
            "-"
        };
        format!(
            "{VERSION}\t{}\t{}\t{}\t{}\t{}\t{detail}",
            self.job,
            self.attempt,
            self.time,
            state_name(self.state),
            self.failure.category,
        )
    }

    fn parse(line: &str) -> Option<Self> {
        let mut fields = line.split('\t');
        if fields.next()? != VERSION {
            return None;
        }
        let job = fields.next()?.parse().ok().filter(|id| *id > 0)?;
        let attempt = fields.next()?.parse().ok().filter(|n| *n > 0)?;
        let time = fields.next()?.parse().ok()?;
        let state = parse_state(fields.next()?)?;
        let category = fields.next()?.parse().ok()?;
        let detail = fields.next().filter(|d| safe(d))?.to_owned();
        if fields.next().is_some() {
            return None;
        }
        Some(Self {
            job,
            attempt,
            time,
            state,
            failure: Failure { category, detail },
        })
    }

    pub fn render(&self) -> String {
        let line = self.line();
        let fields = line
            .split_once('\t')
            .map_or(line.as_str(), |(_, rest)| rest);
        format!("{fields}\t{}", self.failure.category.action())
    }
}

pub fn read(root: &Path) -> io::Result<Vec<Record>> {
    const MAX_BYTES: u64 = 128 * 1024;
    let path = root.join(FILE);
    match path.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
        Ok(m) if !m.is_file() || m.len() > MAX_BYTES => return Err(ErrorKind::InvalidData.into()),
        Ok(_) => (),
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(String::from_utf8_lossy(&bytes)
        .lines()
        .filter_map(Record::parse)
        .take(LIMIT)
        .collect())
}

pub fn append(root: &Path, id: JobId, state: State, failure: Failure) -> io::Result<Record> {
    let mut records = read(root)?;
    let attempt = records
        .iter()
        .filter(|r| r.job == id.0)
        .map(|r| r.attempt)
        .max()
        .unwrap_or(0)
        .saturating_add(1);
    let time = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let record = Record {
        job: id.0,
        attempt,
        time,
        state,
        failure,
    };
    records.push(record.clone());
    let skip = records.len().saturating_sub(LIMIT);
    let mut file = tempfile::NamedTempFile::new_in(root)?;
    for record in &records[skip..] {
        writeln!(file, "{}", record.line())?;
    }
    file.as_file().sync_all()?;
    file.persist(root.join(FILE)).map_err(|e| e.error)?;
    Ok(record)
}

pub fn outcome(root: &Path, id: JobId, state: State, error: Option<&Error>) {
    let failure = match (state, error) {
        (State::Completed, _) => Failure::new(Category::None, "-"),
        (State::Paused | State::Cancelled, _) => Failure::new(Category::Cancelled, "-"),
        (_, Some(error)) => Failure::classify(error),
        (_, None) => Failure::new(Category::Interrupted, "-"),
    };
    if let Err(error) = append(root, id, state, failure) {
        eprintln!("job {}: diagnostics not recorded: {}", id.0, error.kind());
    }
}

pub fn read_text(root: &Path, job: Option<u64>) -> io::Result<String> {
    let mut out = String::new();
    for record in read(root)?
        .iter()
        .filter(|r| job.is_none_or(|id| r.job == id))
    {
        out.push_str(&record.render());
        out.push('\n');
    }
    Ok(out)
}

pub fn print(root: &Path, job: Option<u64>) -> io::Result<()> {
    let mut out = io::stdout().lock();
    for record in read(root)?
        .iter()
        .filter(|r| job.is_none_or(|id| r.job == id))
    {
        writeln!(out, "{}", record.render())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_statuses_and_transport_without_leaking_text() {
        let cases = [
            (
                Error::Status(StatusCode::NOT_FOUND),
                Category::NotFound,
                "http-404",
            ),
            (
                Error::Status(StatusCode::FORBIDDEN),
                Category::Denied,
                "http-403",
            ),
            (
                Error::Status(StatusCode::TOO_MANY_REQUESTS),
                Category::RateLimited,
                "http-429",
            ),
            (
                Error::Status(StatusCode::BAD_GATEWAY),
                Category::Server,
                "http-502",
            ),
            (
                Error::Status(StatusCode::IM_A_TEAPOT),
                Category::Http,
                "http-418",
            ),
            (
                Error::Get(ErrorKind::ConnectionRefused),
                Category::Network,
                "io-ConnectionRefused",
            ),
            (
                Error::Probe(probe::Error::UnexpectedStatus(StatusCode::GONE)),
                Category::NotFound,
                "http-410",
            ),
            (
                Error::Segments(segments::Error::Integrity),
                Category::Integrity,
                "-",
            ),
            (
                Error::Io(io::Error::new(ErrorKind::StorageFull, "/home/user/secret")),
                Category::Storage,
                "io-StorageFull",
            ),
            (
                Error::Io(io::Error::other(
                    "https://user:pw@example.invalid/x?token=1",
                )),
                Category::Unknown,
                "io-Other",
            ),
            (Error::Url, Category::Link, "-"),
        ];
        for (error, category, detail) in cases {
            let failure = Failure::classify(&error);
            assert_eq!(failure, Failure::new(category, detail));
            assert_ne!(category.action(), "");
        }
    }

    #[test]
    fn persists_bounded_numbered_attempts_and_rejects_tampering() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(
            root.join(FILE),
            "v1\t9\t1\t0\tFailed\tnetwork\t/etc/passwd\nv1\t9\t1\t0\tFailed\tbogus\t-\ngarbage\n",
        )?;
        assert_eq!(read(root)?, Vec::new());
        let first = append(
            root,
            JobId(3),
            State::Failed,
            Failure::new(Category::Network, "io-TimedOut"),
        )?;
        let second = append(
            root,
            JobId(3),
            State::Failed,
            Failure::new(Category::Server, "https://x/y"),
        )?;
        assert_eq!((first.attempt, second.attempt), (1, 2));
        let stored = read(root)?;
        assert_eq!(stored[1].failure.detail, "-");
        assert!(stored[1].render().starts_with("3\t2\t"));
        assert!(stored[1].render().ends_with(Category::Server.action()));
        for _ in 0..LIMIT + 5 {
            append(
                root,
                JobId(4),
                State::Completed,
                Failure::new(Category::None, "-"),
            )?;
        }
        let stored = read(root)?;
        assert_eq!(stored.len(), LIMIT);
        assert_eq!(stored.last().map(|r| r.attempt), Some(LIMIT as u64 + 5));
        assert!(stored.iter().all(|r| r.job == 4));
        Ok(())
    }

    #[test]
    fn category_names_round_trip() {
        for (category, name, action) in CATEGORIES {
            assert_eq!(name.parse(), Ok(category));
            assert_eq!(category.to_string(), name);
            assert!(!action.contains('\t'));
        }
    }

    #[test]
    fn typed_provider_states_are_actionable() {
        use jd_download::{filester, gofile, pixeldrain};
        for (error, category, detail) in [
            (
                Error::Pixeldrain(pixeldrain::Error::CaptchaRequired),
                Category::Captcha,
                "-",
            ),
            (
                Error::GoFile(gofile::Error::Password),
                Category::Password,
                "-",
            ),
            (
                Error::Filester(filester::Error::Password),
                Category::Password,
                "-",
            ),
            (
                Error::Cyberfile(jd_download::cyberfile::Error::Password),
                Category::Password,
                "-",
            ),
            (
                Error::Cyberfile(jd_download::cyberfile::Error::Captcha),
                Category::Captcha,
                "-",
            ),
            (
                Error::Cyberfile(jd_download::cyberfile::Error::Private),
                Category::Account,
                "-",
            ),
            (
                Error::Io(std::io::Error::other(jd_download::cyberfile::Error::Fatal)),
                Category::Http,
                "html",
            ),
            (
                Error::GoFile(gofile::Error::Restricted),
                Category::Account,
                "-",
            ),
            (
                Error::Pixeldrain(pixeldrain::Error::Missing),
                Category::NotFound,
                "removed",
            ),
            (Error::GoFile(gofile::Error::Flagged), Category::Link, "-"),
        ] {
            let failure = Failure::classify(&error);
            assert_eq!(
                (failure.category, failure.detail.as_str()),
                (category, detail)
            );
            assert_ne!(failure.category.action(), "");
        }
    }

    #[test]
    fn crawl_errors_classify_and_detect_restrictions() {
        use jd_download::crawl::Error as CrawlErr;
        use jd_download::providers::{DetectionKind, Restriction};
        use std::time::Duration;

        for (err, cat, detail) in [
            (
                Error::Crawl(CrawlErr::NotFound),
                Category::NotFound,
                "removed",
            ),
            (
                Error::Crawl(CrawlErr::PasswordRequired),
                Category::Password,
                "-",
            ),
            (
                Error::Crawl(CrawlErr::CaptchaRequired),
                Category::Captcha,
                "-",
            ),
            (
                Error::Crawl(CrawlErr::AccountRequired),
                Category::Account,
                "-",
            ),
            (Error::Crawl(CrawlErr::Restricted), Category::Denied, "-"),
            (
                Error::Crawl(CrawlErr::RateLimited(Some(Duration::from_secs(30)))),
                Category::RateLimited,
                "-",
            ),
            (Error::Crawl(CrawlErr::Cancelled), Category::Cancelled, "-"),
            (
                Error::Io(std::io::Error::other(CrawlErr::Protocol)),
                Category::Http,
                "html",
            ),
        ] {
            let failure = Failure::classify(&err);
            assert_eq!((failure.category, failure.detail.as_str()), (cat, detail));
        }

        let rate = Error::Crawl(CrawlErr::RateLimited(Some(Duration::from_secs(45))));
        assert_eq!(restriction(&rate), Some(Restriction::RateLimited));
        let det = detection(&rate);
        assert_eq!(
            det.as_ref().map(|d| d.kind),
            Some(DetectionKind::RateLimited)
        );
        assert_eq!(det.and_then(|d| d.retry_after_secs), Some(45));

        let cap = Error::Crawl(CrawlErr::CaptchaRequired);
        assert_eq!(
            detection(&cap).map(|d| d.kind),
            Some(DetectionKind::PageChallenge)
        );
        assert_eq!(
            restriction(&Error::Crawl(CrawlErr::AccountRequired)),
            Some(Restriction::Account)
        );
        assert_eq!(
            restriction(&Error::Crawl(CrawlErr::Restricted)),
            Some(Restriction::Private)
        );
    }
}
