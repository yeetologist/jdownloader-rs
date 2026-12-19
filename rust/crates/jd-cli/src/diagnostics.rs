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
            None => match error
                .get_ref()
                .and_then(|e| e.downcast_ref::<jd_download::cyberfile::Error>())
            {
                Some(e) => Self::cyberfile(*e),
                None => match error
                    .get_ref()
                    .and_then(|e| e.downcast_ref::<jd_download::xfs::Error>())
                {
                    Some(e) => Self::xfs(*e),
                    None => match error
                        .get_ref()
                        .and_then(|e| e.downcast_ref::<jd_download::kvs::Error>())
                    {
                        Some(e) => Self::kvs(*e),
                        None => Self::kind(error.kind()),
                    },
                },
            },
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
pub fn restriction(error: &Error) -> Option<Restriction> {
    use jd_download::{cyberfile, filester, gofile, kvs, pixeldrain, streamcash, xfs};
    let typed = match error {
        Error::GoFile(gofile::Error::RateLimited | gofile::Error::Throttled(_))
        | Error::Pixeldrain(pixeldrain::Error::RateLimited)
        | Error::Filester(filester::Error::RateLimited) => Some(Restriction::RateLimited),
        Error::Pixeldrain(pixeldrain::Error::Blocked)
        | Error::Filester(filester::Error::Unavailable)
        | Error::Cyberfile(cyberfile::Error::Unavailable(_))
        | Error::Xfs(xfs::Error::Unavailable(_))
        | Error::Kvs(kvs::Error::Unavailable(_))
        | Error::Streamcash(streamcash::Error::Unavailable(_)) => Some(Restriction::Unavailable),
        Error::Cyberfile(cyberfile::Error::Private) | Error::Kvs(kvs::Error::Private) => {
            Some(Restriction::Private)
        }
        Error::Cyberfile(cyberfile::Error::Unsupported)
        | Error::Xfs(xfs::Error::Unsupported | xfs::Error::Refused)
        | Error::Kvs(kvs::Error::Unsupported)
        | Error::Streamcash(streamcash::Error::Unsupported) => Some(Restriction::Unsupported),
        Error::Xfs(xfs::Error::Premium) => Some(Restriction::Premium),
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
}
