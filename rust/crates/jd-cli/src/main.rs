mod activation;
mod attention;
mod automation;
mod collection;
mod collection_cli;
mod commands;
mod daemon;
mod diagnostics;
mod engine;
mod existing;
mod extraction;
mod grabber;
mod history;
mod insights;
mod legacy_import;
mod live_queue;
mod media;
mod mirrors;
mod package_cli;
mod queued;
mod schedule_watch;
mod schedule_watch_cli;
mod secrets;
mod session;
mod transfer;
mod unified;
use http::{HeaderMap, Response, StatusCode, header};
use jd_download::{
    destination::{self, Reservation, Root},
    integrity::{Digest, HashWriter, ParseDigestError},
    publish::Collision,
    runner, transport,
};
use jd_form::cancel::CancelToken;
use std::{
    env,
    ffi::OsString,
    io::{self, Read},
    path::{Path, PathBuf},
    process::ExitCode,
};
use url::Url;

const USAGE: &str = "Usage: jd-cli download URL --output PATH [--sha256 HEX]";

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("{USAGE}")]
    Usage,
    #[error(transparent)]
    Command(#[from] commands::Error),
    #[error(transparent)]
    Catalog(#[from] jd_download::catalog::Error),
    #[error(transparent)]
    Recovery(#[from] jd_download::reconcile::Error),
    #[error(transparent)]
    Range(#[from] jd_download::rangeget::Error),
    #[error(transparent)]
    Parallel(#[from] jd_download::parallel::Error),
    #[error(transparent)]
    Integrity(#[from] jd_download::integrity::Error),
    #[error(transparent)]
    Package(#[from] jd_download::packages::Error),
    #[error(transparent)]
    PackageOps(#[from] jd_download::package_ops::Error),
    #[error(transparent)]
    Inbox(#[from] jd_download::direct::InboxError),
    #[error(transparent)]
    Plugin(#[from] jd_download::plugin::Error),
    #[error(transparent)]
    Grab(#[from] jd_download::grab::Error),
    #[error(transparent)]
    Probe(#[from] jd_download::probe::Error),
    #[error(transparent)]
    Segments(#[from] jd_download::segments::Error),
    #[error(transparent)]
    Bulk(#[from] jd_download::bulk::Error),
    #[error(transparent)]
    Archive(#[from] jd_download::archive::Error),
    #[error(transparent)]
    ExtractionQueue(#[from] jd_download::extraction::run::Error),
    #[error(transparent)]
    ExtractionStore(#[from] jd_download::extraction::store::Error),
    #[error(transparent)]
    ArchivePassword(#[from] jd_download::extraction::passwords::Error),
    #[error(transparent)]
    Automation(#[from] jd_download::automation::AutomationError),
    #[error(transparent)]
    Metadata(#[from] jd_download::metadata::Error),
    #[error(transparent)]
    LinkMeta(#[from] jd_download::linkmeta::Error),
    #[error(transparent)]
    Mirror(#[from] jd_download::mirrors::Error),
    #[error(transparent)]
    Schedule(#[from] jd_download::schedule::Error),
    #[error(transparent)]
    Watch(#[from] jd_download::folderwatch::Error),
    #[error(transparent)]
    InsightsHistory(#[from] jd_download::insights::history::Error),
    #[error(transparent)]
    InsightsProfiles(#[from] jd_download::insights::profiles::Error),
    #[error(transparent)]
    InsightsTroubleshoot(#[from] jd_download::insights::troubleshoot::Error),
    #[error("one or more selected links could not be queued")]
    Promotion(u8),
    #[error("daemon already running")]
    DaemonRunning,
    #[error(
        "invalid desktop-settings.json; repair the saved queue defaults before starting the daemon"
    )]
    DaemonSettings,
    #[error("invalid engine-session.json; remove it to reset the background session")]
    DaemonSession,
    #[error("queue busy")]
    QueueBusy,
    #[error("one or more downloads failed")]
    Failed,
    #[error("{} already exists and was kept; decide with `jd-cli conflicts`", .0.display())]
    Exists(PathBuf),
    #[error("{} already exists and was kept; skipped by the existing-file policy", .0.display())]
    Skipped(PathBuf),
    #[error("conflict: {0}")]
    Conflict(&'static str),
    #[error(transparent)]
    Conflicts(#[from] jd_download::conflicts::Error),
    #[error(transparent)]
    Attention(#[from] jd_download::attention::Error),
    #[error(transparent)]
    ManualImport(#[from] jd_download::manual_import::Error),
    #[error("expected an HTTP or HTTPS URL without credentials")]
    Url,
    #[error("expected a file path with a UTF-8 filename")]
    Path,
    #[error(transparent)]
    Digest(#[from] ParseDigestError),
    #[error(transparent)]
    Destination(#[from] destination::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    GoFile(#[from] jd_download::gofile::Error),
    #[error(transparent)]
    Pixeldrain(#[from] jd_download::pixeldrain::Error),
    #[error(transparent)]
    Filester(#[from] jd_download::filester::Error),
    #[error(transparent)]
    Cyberfile(#[from] jd_download::cyberfile::Error),
    #[error(transparent)]
    Xfs(#[from] jd_download::xfs::Error),
    #[error(transparent)]
    Kvs(#[from] jd_download::kvs::Error),
    #[error(transparent)]
    Streamcash(#[from] jd_download::streamcash::Error),
    #[error(transparent)]
    GoogleDrive(#[from] jd_download::googledrive::Error),
    #[error(transparent)]
    Mediafire(#[from] jd_download::mediafire::Error),
    #[error(transparent)]
    K2s(#[from] jd_download::k2s::Error),
    #[error(transparent)]
    Turbobit(#[from] jd_download::turbobit::Error),
    #[error(transparent)]
    Rapidgator(#[from] jd_download::rapidgator::Error),
    #[error(transparent)]
    Templates(#[from] jd_download::templates::Error),
    #[error(transparent)]
    Hosts(#[from] jd_download::hosts::Error),
    #[error(transparent)]
    Crawl(#[from] jd_download::crawl::Error),
    #[error(transparent)]
    LegacyImport(#[from] jd_download::legacy_import::Error),
    #[error("{0}")]
    LegacyImportUsage(String),
    #[error("could not request Bunkr page: {0}")]
    PageRequest(io::Error),
    #[error("GET failed: {0}")]
    Get(io::ErrorKind),
    #[error("expected HTTP 200, received {0}")]
    Status(StatusCode),
    #[error("unexpected HTTP content encoding")]
    Encoding,
    #[error("expected a full response with a single valid Content-Length")]
    Length,
    #[error("download failed: {0}")]
    Run(#[source] runner::Error),
    #[error(transparent)]
    Expected(#[from] jd_download::expect::Mismatch),
    #[error("server returned a web page instead of a file")]
    WebPage,
    #[error("received size differs from the provider's verified size")]
    Size,
    #[error("{0}")]
    Media(String),
}

struct Download {
    url: Url,
    output: PathBuf,
    digest: Option<Digest>,
}

impl Download {
    fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Option<Self>, Error> {
        let command = args.next().ok_or(Error::Usage)?;
        if command == "--help" || command == "-h" {
            return Ok(None);
        }
        if command != "download" {
            return Err(Error::Usage);
        }
        let raw = args.next().ok_or(Error::Usage)?;
        if raw == "--help" || raw == "-h" {
            return Ok(None);
        }
        let url = Url::parse(raw.to_str().ok_or(Error::Url)?).map_err(|_| Error::Url)?;
        if !matches!(url.scheme(), "http" | "https")
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(Error::Url);
        }
        let mut output = None;
        let mut digest = None;
        while let Some(flag) = args.next() {
            let value = args.next().ok_or(Error::Usage)?;
            match flag.to_str() {
                Some("--output") if output.is_none() => output = Some(PathBuf::from(value)),
                Some("--sha256") if digest.is_none() => {
                    let hex = value.to_str().ok_or(Error::Usage)?;
                    digest = Some(hex.to_ascii_lowercase().parse()?);
                }
                _ => return Err(Error::Usage),
            }
        }
        Ok(Some(Self {
            url,
            output: output.ok_or(Error::Usage)?,
            digest,
        }))
    }
}

fn reserve(path: &Path) -> Result<Reservation, Error> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(Error::Path)?;
    if !path
        .as_os_str()
        .as_encoded_bytes()
        .ends_with(name.as_bytes())
    {
        return Err(Error::Path);
    }
    let parent = path.parent().ok_or(Error::Path)?;
    let root = Root::approve_trusted(env::current_dir()?.join(parent))?;
    Ok(root.reserve(name, Collision::Fail)?)
}

fn reserve_replacing(
    path: &Path,
    confirmed: jd_download::conflicts::Identity,
) -> Result<Reservation, Error> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(Error::Path)?;
    let parent = path.parent().ok_or(Error::Path)?;
    let root = Root::approve_trusted(env::current_dir()?.join(parent))?;
    Ok(root.reserve_replacing(name, confirmed)?)
}

fn length(response: &Response<impl Read>) -> Result<u64, Error> {
    if response.status() != StatusCode::OK {
        return Err(Error::Status(response.status()));
    }
    let headers = response.headers();
    if headers
        .get_all(header::CONTENT_ENCODING)
        .iter()
        .any(|value| !value.as_bytes().eq_ignore_ascii_case(b"identity"))
    {
        return Err(Error::Encoding);
    }
    let mut lengths = headers.get_all(header::CONTENT_LENGTH).iter();
    let field = lengths.next().ok_or(Error::Length)?;
    if lengths.next().is_some()
        || headers.contains_key(header::TRANSFER_ENCODING)
        || headers.contains_key(header::CONTENT_RANGE)
        || !field.as_bytes().iter().all(u8::is_ascii_digit)
    {
        return Err(Error::Length);
    }
    field
        .to_str()
        .ok()
        .and_then(|s| s.parse().ok())
        .ok_or(Error::Length)
}

fn save(
    mut body: impl Read,
    slot: Reservation,
    total: u64,
    digest: Option<Digest>,
    checks: &jd_download::expect::Checks,
) -> io::Result<PathBuf> {
    let mut stage = checks.tee(slot.stage(total).map_err(io::Error::other)?);
    if let Some(expected) = digest {
        let mut writer = HashWriter::new(&mut stage);
        io::copy(&mut body, &mut writer)?;
        writer.finish(total, expected).map_err(io::Error::other)?;
    } else {
        io::copy(&mut body, &mut stage)?;
    }
    stage
        .finish()
        .map_err(io::Error::other)?
        .publish()
        .map_err(io::Error::other)
}

async fn download(job: Download) -> Result<(), Error> {
    let native = queued::providers::supported(&job.url);
    let url = if native {
        job.url
    } else {
        queued::resolve_page(job.url)?.request()?
    };
    let slot = reserve(&job.output)?;
    let temp = tempfile::tempdir()?;
    let db = temp.path().join("queue.db");
    let token = CancelToken::default();
    let client = transport::Client::new()?;
    let mut digest = job.digest;
    let mut checks = jd_download::expect::Checks::default();
    let response = if native {
        let file = transfer::single(&url, &token)?;
        digest = digest.or(file.digest);
        checks = file.checks;
        Ok(file.response)
    } else if jd_download::gofile::is_entry(&url)? {
        jd_download::gofile::File::resolve(&url)?.get(&client, &HeaderMap::new())
    } else if jd_download::pixeldrain::is_entry(&url) {
        jd_download::pixeldrain::File::resolve(&url)?.get(&client, &HeaderMap::new())
    } else if jd_download::filester::is_file(&url) {
        jd_download::filester::File::resolve(&url)?.get(&client, &HeaderMap::new())
    } else if jd_download::cyberfile::is_file(&url) {
        jd_download::cyberfile::File::resolve(&url, crate::secrets::book(), &token)?
            .get(&client, &HeaderMap::new())
    } else {
        client.get(url.as_str(), &HeaderMap::new())
    }
    .map_err(|e| Error::Get(e.kind()))?;
    if jd_download::expect::looks_like_page(response.headers()) {
        return Err(Error::WebPage);
    }
    let total = length(&response)?;
    let mut input = Some((response.into_body(), slot));
    let path = runner::run_one(&db, total, &token, 1, || {
        let (body, slot) = input
            .take()
            .ok_or_else(|| io::Error::other("response already consumed"))?;
        save(body, slot, total, digest, &checks)
    })
    .await
    .map_err(Error::Run)?;
    println!("Saved {total} bytes to {}", path.display());
    Ok(())
}

fn temporary(output: &Path) -> Result<(), Error> {
    let slot = reserve(output)?;
    let mut raw = String::new();
    io::stdin().take(8193).read_to_string(&mut raw)?;
    if raw.len() > 8192 {
        return Err(Error::Url);
    }
    let response = jd_download::ephemeral::get(raw.trim_end_matches(['\r', '\n']))?;
    drop(raw);
    if jd_download::expect::looks_like_page(response.headers()) {
        return Err(Error::WebPage);
    }
    let total = length(&response)?;
    let path = save(
        response.into_body(),
        slot,
        total,
        None,
        &jd_download::expect::Checks::default(),
    )?;
    println!("Saved {total} bytes to {}", path.display());
    Ok(())
}

fn run() -> Result<(), Error> {
    let raw_args = secrets::take(env::args_os().skip(1).collect())?;
    let mut media_iter = raw_args.clone().into_iter();
    if let Some((state, cmd)) = media::parse_command(&mut media_iter)? {
        let root = match state {
            Some(dir) => dir,
            None => env::current_dir()?.join(".jd-state"),
        };
        return tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(media::run_command(&root, cmd));
    }
    if let Some((state, request)) = existing::parse_command(&raw_args)? {
        let root = match state {
            Some(dir) => dir,
            None => env::current_dir()?.join(".jd-state"),
        };
        return tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(existing::run_command(&root, request));
    }
    if let Some((state, request)) = engine::parse_command(&raw_args)? {
        let root = match state {
            Some(dir) => dir,
            None => env::current_dir()?.join(".jd-state"),
        };
        return engine::run_command(&root, request);
    }
    let mut pkg_iter = raw_args.clone().into_iter();
    if let Some((state, cmd)) = package_cli::parse_command(&mut pkg_iter)? {
        let root = match state {
            Some(dir) => dir,
            None => env::current_dir()?.join(".jd-state"),
        };
        return tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(package_cli::run_command(&root, cmd));
    }
    let mut queue_iter = raw_args.clone().into_iter();
    if let Some((state, cmd)) = live_queue::parse_command(&mut queue_iter)? {
        let root = match state {
            Some(dir) => dir,
            None => env::current_dir()?.join(".jd-state"),
        };
        return tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(live_queue::run_command(&root, cmd));
    }
    let mut args = raw_args.into_iter().peekable();
    if args.peek().is_some_and(|s| s == "legacy-import") {
        let _ = args.next();
        return legacy_import::run(args);
    }
    if args
        .peek()
        .is_some_and(|s| s != "download" && s != "--help" && s != "-h")
    {
        let parsed = commands::parse(args)?;
        return tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(queued::run(parsed));
    }
    let Some(job) = Download::parse(args)? else {
        println!("{USAGE}\n{}", commands::USAGE);
        return Ok(());
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()?
        .block_on(download(job))
}

impl Error {
    fn desktop_code(&self) -> u8 {
        use jd_download::{
            cyberfile::Error as Cyberfile, filester::Error as Filester, gofile::Error as GoFile,
            grab::Error as Grab, k2s::Error as K2s, pixeldrain::Error as Pixeldrain,
            turbobit::Error as Turbobit,
        };
        if matches!(self, Self::GoogleDrive(_) | Self::Mediafire(_)) {
            use jd_download::providers::Restriction;
            return match diagnostics::restriction(self) {
                Some(Restriction::Private | Restriction::Account | Restriction::Premium) => 81,
                Some(Restriction::Captcha) => 82,
                Some(Restriction::Password) => 75,
                Some(Restriction::Removed) => 74,
                Some(Restriction::RateLimited) => 77,
                Some(Restriction::Unavailable) => 78,
                _ => 73,
            };
        }
        match self {
            Self::Promotion(code) => *code,
            Self::Grab(Grab::DynamicOnly) => 20,
            Self::Grab(Grab::Service) => 30,
            Self::Grab(Grab::NoMedia | Grab::InvalidIntermediate) => 21,
            Self::Grab(Grab::NoFiles) => 22,
            Self::Catalog(jd_download::catalog::Error::Duplicate) => 23,
            Self::Destination(destination::Error::Occupied { .. }) => 24,
            Self::Command(commands::Error::Filename)
            | Self::Destination(destination::Error::InvalidName(_)) => 25,
            Self::QueueBusy => 26,
            Self::Status(StatusCode::NOT_FOUND | StatusCode::GONE) => 27,
            Self::Status(_) => 28,
            Self::PageRequest(_) => 29,
            Self::GoFile(GoFile::Request) => 31,
            Self::GoFile(GoFile::Invalid) => 32,
            Self::GoFile(GoFile::Restricted) => 33,
            Self::GoFile(GoFile::Password) => 34,
            Self::GoFile(GoFile::Empty) => 35,
            Self::GoFile(GoFile::Missing) => 36,
            Self::GoFile(GoFile::RateLimited | GoFile::Throttled(_)) => 37,
            Self::GoFile(GoFile::Limit) => 38,
            Self::GoFile(GoFile::Page) => 39,
            Self::GoFile(GoFile::Flagged) => 40,
            Self::Pixeldrain(Pixeldrain::Request) => 41,
            Self::Pixeldrain(Pixeldrain::Invalid) => 42,
            Self::Pixeldrain(Pixeldrain::Missing) => 43,
            Self::Pixeldrain(Pixeldrain::Empty) => 44,
            Self::Pixeldrain(Pixeldrain::RateLimited) => 45,
            Self::Pixeldrain(Pixeldrain::CaptchaRequired) => 46,
            Self::Pixeldrain(Pixeldrain::Limit) => 47,
            Self::Pixeldrain(Pixeldrain::Page) => 48,
            Self::Pixeldrain(Pixeldrain::InvalidIndex) => 49,
            Self::Pixeldrain(Pixeldrain::Blocked) => 50,
            Self::Filester(Filester::Request) => 51,
            Self::Filester(Filester::Invalid) => 52,
            Self::Filester(Filester::Missing) => 53,
            Self::Filester(Filester::Password) => 54,
            Self::Filester(Filester::Empty) => 55,
            Self::Filester(Filester::RateLimited) => 56,
            Self::Filester(Filester::Unavailable) => 57,
            Self::Filester(Filester::Limit) => 58,
            Self::Filester(Filester::Page) => 59,
            Self::Cyberfile(Cyberfile::Request)
            | Self::K2s(K2s::Request)
            | Self::Turbobit(Turbobit::Request) => 60,
            Self::Cyberfile(Cyberfile::Invalid | Cyberfile::Unsupported | Cyberfile::Fatal)
            | Self::K2s(K2s::Invalid | K2s::Fatal)
            | Self::Turbobit(Turbobit::Invalid | Turbobit::Fatal) => 61,
            Self::Cyberfile(Cyberfile::Missing)
            | Self::K2s(K2s::Missing)
            | Self::Turbobit(Turbobit::Missing) => 62,
            Self::Cyberfile(Cyberfile::Password) => 63,
            Self::Cyberfile(Cyberfile::Empty)
            | Self::K2s(K2s::Empty)
            | Self::Turbobit(Turbobit::Empty) => 64,
            Self::Cyberfile(Cyberfile::RateLimited(_))
            | Self::K2s(K2s::RateLimited(_))
            | Self::Turbobit(Turbobit::RateLimited(_)) => 65,
            Self::Cyberfile(Cyberfile::Unavailable(_))
            | Self::K2s(K2s::Unavailable(_))
            | Self::Turbobit(Turbobit::Unavailable(_)) => 66,
            Self::Cyberfile(Cyberfile::Limit)
            | Self::K2s(K2s::Limit)
            | Self::Turbobit(Turbobit::Limit) => 67,
            Self::Cyberfile(Cyberfile::Page)
            | Self::K2s(K2s::Page)
            | Self::Turbobit(Turbobit::Page) => 68,
            Self::Cyberfile(Cyberfile::Private)
            | Self::K2s(K2s::Premium | K2s::Private)
            | Self::Turbobit(Turbobit::Premium) => 69,
            Self::Cyberfile(Cyberfile::Captcha)
            | Self::K2s(K2s::Captcha)
            | Self::Turbobit(Turbobit::Captcha) => 70,
            Self::Cyberfile(Cyberfile::Partial(_))
            | Self::K2s(K2s::Partial(_))
            | Self::Turbobit(Turbobit::Partial(_)) => 71,
            _ => self.file_host_code(),
        }
    }
    fn file_host_code(&self) -> u8 {
        use jd_download::{rapidgator::Error as Rapidgator, xfs::Error as Xfs};
        match self {
            Self::Xfs(Xfs::Request)
            | Self::Kvs(jd_download::kvs::Error::Request | jd_download::kvs::Error::Cancelled)
            | Self::Streamcash(
                jd_download::streamcash::Error::Request | jd_download::streamcash::Error::Cancelled,
            )
            | Self::Templates(
                jd_download::templates::Error::Request | jd_download::templates::Error::Cancelled,
            )
            | Self::Hosts(
                jd_download::hosts::Error::Request | jd_download::hosts::Error::Cancelled,
            )
            | Self::Crawl(
                jd_download::crawl::Error::Network
                | jd_download::crawl::Error::Protocol
                | jd_download::crawl::Error::Io
                | jd_download::crawl::Error::Cancelled,
            ) => 72,
            Self::Xfs(Xfs::Invalid | Xfs::Unsupported)
            | Self::Kvs(jd_download::kvs::Error::Invalid | jd_download::kvs::Error::Unsupported)
            | Self::Streamcash(
                jd_download::streamcash::Error::Invalid
                | jd_download::streamcash::Error::Unsupported,
            )
            | Self::Templates(
                jd_download::templates::Error::Invalid | jd_download::templates::Error::Unsupported,
            )
            | Self::Hosts(
                jd_download::hosts::Error::Invalid | jd_download::hosts::Error::Unsupported,
            )
            | Self::Crawl(
                jd_download::crawl::Error::InvalidUrl | jd_download::crawl::Error::Unsupported,
            ) => 73,
            Self::Xfs(Xfs::Missing)
            | Self::Kvs(jd_download::kvs::Error::Missing)
            | Self::Streamcash(jd_download::streamcash::Error::Missing)
            | Self::Templates(jd_download::templates::Error::Missing)
            | Self::Hosts(jd_download::hosts::Error::Missing)
            | Self::Crawl(jd_download::crawl::Error::NotFound) => 74,
            Self::Xfs(Xfs::Password)
            | Self::Hosts(jd_download::hosts::Error::Password)
            | Self::Crawl(jd_download::crawl::Error::PasswordRequired) => 75,
            Self::Xfs(Xfs::Empty) | Self::Crawl(jd_download::crawl::Error::Empty) => 76,
            Self::Xfs(Xfs::RateLimited(_))
            | Self::Hosts(jd_download::hosts::Error::RateLimited(_))
            | Self::Crawl(jd_download::crawl::Error::RateLimited(_)) => 77,
            Self::Xfs(Xfs::Unavailable(_))
            | Self::Kvs(jd_download::kvs::Error::Unavailable(_))
            | Self::Streamcash(jd_download::streamcash::Error::Unavailable(_))
            | Self::Templates(jd_download::templates::Error::Unavailable(_))
            | Self::Hosts(jd_download::hosts::Error::Unavailable(_)) => 78,
            Self::Xfs(Xfs::Limit) => 79,
            Self::Xfs(Xfs::Page) => 80,
            Self::Xfs(Xfs::Premium | Xfs::Account)
            | Self::Kvs(jd_download::kvs::Error::Private)
            | Self::Templates(jd_download::templates::Error::Private)
            | Self::Hosts(
                jd_download::hosts::Error::Private
                | jd_download::hosts::Error::Account
                | jd_download::hosts::Error::Premium,
            )
            | Self::Crawl(
                jd_download::crawl::Error::Restricted | jd_download::crawl::Error::AccountRequired,
            ) => 81,
            Self::Xfs(Xfs::Captcha)
            | Self::Kvs(jd_download::kvs::Error::Captcha)
            | Self::Streamcash(jd_download::streamcash::Error::Captcha)
            | Self::Templates(jd_download::templates::Error::Captcha)
            | Self::Hosts(jd_download::hosts::Error::Captcha)
            | Self::Crawl(jd_download::crawl::Error::CaptchaRequired) => 82,
            Self::Xfs(Xfs::Partial(_)) => 83,
            Self::Xfs(Xfs::Refused) => 84,
            Self::Rapidgator(Rapidgator::Request) => 85,
            Self::Rapidgator(Rapidgator::Invalid | Rapidgator::Unsupported | Rapidgator::Fatal) => {
                86
            }
            Self::Rapidgator(Rapidgator::Missing) => 87,
            Self::Rapidgator(Rapidgator::Password) => 88,
            Self::Rapidgator(Rapidgator::Captcha) => 89,
            Self::Rapidgator(Rapidgator::AccountRequired | Rapidgator::PremiumOnly) => 90,
            Self::Rapidgator(Rapidgator::RateLimited(_)) => 91,
            Self::Rapidgator(Rapidgator::Unavailable(_) | Rapidgator::RangeRejected) => 92,
            Self::Rapidgator(Rapidgator::Page) => 93,
            _ => 1,
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("jd-cli: {error}");
            if env::var_os("JD_DESKTOP_ERRORS").as_deref() == Some(std::ffi::OsStr::new("1")) {
                ExitCode::from(error.desktop_code())
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

#[cfg(test)]
mod desktop_tests {
    use super::*;
    use jd_download::grab::Error as Grab;

    #[test]
    fn gofile_codes_survive_bulk_promotion() {
        use jd_download::gofile::Error as GoFile;
        for (error, code) in [
            (GoFile::Request, 31),
            (GoFile::Invalid, 32),
            (GoFile::Restricted, 33),
            (GoFile::Password, 34),
            (GoFile::Empty, 35),
            (GoFile::Missing, 36),
            (GoFile::RateLimited, 37),
            (GoFile::Limit, 38),
            (GoFile::Page, 39),
            (GoFile::Flagged, 40),
        ] {
            let single = Error::GoFile(error).desktop_code();
            assert_eq!(single, code);
            assert_eq!(Error::Promotion(single).desktop_code(), code);
        }
    }

    #[test]
    fn classify_page_failures_for_single_and_bulk_queueing() {
        for (error, code) in [
            (Grab::DynamicOnly, 20),
            (Grab::NoMedia, 21),
            (Grab::InvalidIntermediate, 21),
            (Grab::NoFiles, 22),
        ] {
            let single = Error::Grab(error).desktop_code();
            assert_eq!(single, code);
            assert_eq!(Error::Promotion(single).desktop_code(), code);
        }
    }
}
