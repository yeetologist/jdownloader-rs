use jd_download::{
    backoff, direct::Direct, integrity::Digest, plugin::Registry, publish::validate_name,
    retry::Policy, throttle, transport::Timeouts,
};
use jd_form::cancel::CancelToken;
use std::{ffi::OsString, path::PathBuf};
use url::Url;

pub const USAGE: &str =
    "Usage: jd-cli [--state DIR] add URL [--output PATH] [--sha256 HEX] [--package NAME]
       jd-cli [--state DIR] grab FILE|- [--base URL] [--expand] [--selected] [--json]
       jd-cli [--state DIR] grab PROVIDER_URL
       jd-cli [--state DIR] links [SELECTION|--json]
       jd-cli [--state DIR] media-items queue SELECTION [--package NAME]|remove SELECTION|retry SELECTION|playlist SELECTION
       jd-cli [--state DIR] media-items set ID [--quality Q] [--audio A] [--subtitles LANGS]
       jd-cli [--state DIR] check ID
       jd-cli [--state DIR] add-links SELECTION [--package NAME]
       jd-cli [--state DIR] remove-links SELECTION
       jd-cli [--state DIR] filtered|clear-filtered
       jd-cli [--state DIR] collection rules [--json]|export [FILE]|import FILE [--dry-run]|rollback
       jd-cli [--state DIR] collection enable|disable|remove ID|move ID POSITION
       jd-cli [--state DIR] collection preview URL [--name NAME] [--size BYTES] [--available BOOL]
       jd-cli [--state DIR] collection explain ID|state|confirm [--dry-run]
       jd-cli [--state DIR] restore-filtered SELECTION
       jd-cli [--state DIR] edit-package NAME [--name NAME] [--folder DIR] [--priority INTEGER]
       jd-cli [--state DIR] remove-package NAME
       jd-cli [--state DIR] unbind JOB_ID
       jd-cli [--state DIR] daemon [--auto]|daemon-stop|daemon-status
       jd-cli [--state DIR] serve PORT [--start]
       jd-cli extract ARCHIVE DEST [--password TEXT]... [--existing fail|skip|rename] [--delete-archive]
       jd-cli download-temporary --output PATH < URL_FILE
       jd-cli [--state DIR] add-link ID [--output PATH] [--sha256 HEX] [--package NAME]
       jd-cli [--state DIR] add-package NAME [--folder DIR] [--priority INTEGER]
       jd-cli [--state DIR] packages
       jd-cli [--state DIR] status|events
       jd-cli [--state DIR] limit RATE [--job ID]
       jd-cli [--state DIR] list
       jd-cli [--state DIR] start [--jobs N] [--per-host N] [--connections N] [--extract]
             [--connect-timeout SECS] [--stall-timeout SECS] [--retries N] [--retry-window SECS] [--defer]
       jd-cli [--state DIR] waits [--json] | waits clear JOB_ID|--host HOST|--all
       jd-cli [--state DIR] attention [list|review|skip|cancel|retry|open-url|expire] ...
       jd-cli [--state DIR] history [--json|policy|prune|redownload ...]
       jd-cli [--state DIR] profile list|show|save|host|activate|deactivate|remove|resolve ...
       jd-cli [--state DIR] disk [--json]
       jd-cli [--state DIR] troubleshoot [--json] [--job ID] [--export]
       jd-cli [--state DIR] logs [JOB_ID]
       jd-cli [--state DIR] forget ID
       jd-cli [--state DIR] pause ID
       jd-cli [--state DIR] resume ID
       jd-cli [--state DIR] retry ID
       jd-cli [--state DIR] cancel ID
       jd-cli [--state DIR] mirror add|list|show|group|ungroup|prefer|priority|pause|resume|cancel|history ...
       jd-cli [--state DIR] schedule add|list|enable|disable|remove|runs|notifications|tick [...]
       jd-cli [--state DIR] watch add|list|enable|disable|remove|scan|status [...]
       jd-cli [--state DIR] extraction list|settings|enqueue|run|retry|cancel|remove [...]";

pub struct Args {
    pub root: PathBuf,
    pub command: Command,
}

pub enum Source {
    Url(Url),
    Link(u64),
}

pub enum Command {
    Add {
        source: Source,
        output: Option<PathBuf>,
        digest: Option<Digest>,
        package: Option<String>,
    },
    RemotePage(Url),
    Grab {
        input: PathBuf,
        base: Option<Url>,
        expand: bool,
        selected: bool,
        json: bool,
    },
    Links(Option<String>),
    LinksJson,
    MediaItems(Vec<OsString>),
    Check(u64),
    Promote {
        selection: String,
        package: Option<String>,
    },
    RemoveLinks(String),
    Filtered,
    RestoreFiltered(String),
    ClearFiltered,
    Edit {
        name: String,
        rename: Option<String>,
        folder: Option<PathBuf>,
        priority: Option<i32>,
    },
    RemovePackage(String),
    Unbind(u64),
    Daemon,
    DaemonAuto,
    DaemonStop,
    DaemonStatus,
    Rules(Vec<OsString>),
    Collection(Vec<OsString>),
    Serve {
        port: u16,
        start: bool,
    },
    Extract {
        source: PathBuf,
        dest: PathBuf,
        options: jd_download::archive::Options,
    },
    Temporary(PathBuf),
    Package {
        name: String,
        folder: PathBuf,
        priority: i32,
    },
    Packages,
    Status,
    Events,
    Limit {
        rate: u64,
        job: Option<u64>,
    },
    List,
    History,
    HistoryQuery(Vec<OsString>),
    Profile(Vec<OsString>),
    Disk(Vec<OsString>),
    Troubleshoot(Vec<OsString>),
    Attention(Vec<OsString>),
    Logs(Option<u64>),
    Forget(u64),
    Start {
        jobs: usize,
        per_host: usize,
        connections: usize,
        extract: bool,
        defer: bool,
        timeouts: Timeouts,
        retry: Policy,
    },
    Pause(u64),
    Resume(u64),
    Retry(u64),
    Cancel(u64),
    Mirror(Vec<OsString>),
    Schedule(Vec<OsString>),
    Watch(Vec<OsString>),
    Extraction(Vec<OsString>),
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{USAGE}")]
    Usage,
    #[error("expected an HTTP or HTTPS URL without credentials, query or fragment")]
    Url,
    #[error("cannot derive a safe filename; specify --output PATH")]
    Filename,
    #[error("expected an output path with a portable UTF-8 filename")]
    Output,
    #[error("expected 64 hexadecimal digits for SHA-256")]
    Digest,
    #[error("expected a positive job ID within database range")]
    Id,
    #[error("expected a concurrency limit between 1 and 256")]
    Limit,
    #[error("expected 1–16 connections and at most 256 connections across jobs")]
    Connections,
    #[error(
        "expected timeouts of 1–3600 seconds, 1–100 attempts and a retry window of 1–86400 seconds"
    )]
    Network,
    #[error(transparent)]
    Rate(#[from] throttle::Error),
}

fn inbox(verb: &str, args: &mut impl Iterator<Item = OsString>) -> Result<Command, Error> {
    Ok(match verb {
        "restore-filtered" => Command::RestoreFiltered(text(args)?),
        "clear-filtered" => Command::ClearFiltered,
        "links" => match args.next() {
            Some(flag) if flag == "--json" => Command::LinksJson,
            other => Command::Links(
                other
                    .map(|s| s.into_string().map_err(|_| Error::Usage))
                    .transpose()?,
            ),
        },
        _ => Command::Filtered,
    })
}

pub fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Args, Error> {
    let mut verb = args.next().ok_or(Error::Usage)?;
    let root = if verb == "--state" {
        let path = path_arg(args.next().ok_or(Error::Usage)?)?;
        verb = args.next().ok_or(Error::Usage)?;
        path
    } else {
        PathBuf::from(".jd-state")
    };
    let command = match verb.to_str() {
        Some("add") => add(Source::Url(queued_url(&text(&mut args)?)?), &mut args)?,
        Some("add-link") => add(Source::Link(job_id(args.next().as_deref())?), &mut args)?,
        Some("check") => Command::Check(job_id(args.next().as_deref())?),
        Some("add-links") => promote(&mut args)?,
        Some("remove-links") => Command::RemoveLinks(text(&mut args)?),
        Some(verb @ ("links" | "filtered" | "restore-filtered" | "clear-filtered")) => {
            inbox(verb, &mut args)?
        }
        Some("remove-package") => Command::RemovePackage(text(&mut args)?),
        Some("unbind") => Command::Unbind(job_id(args.next().as_deref())?),
        Some("daemon") => match args.next() {
            None => Command::Daemon,
            Some(flag) if flag == "--auto" => Command::DaemonAuto,
            Some(_) => return Err(Error::Usage),
        },
        Some("daemon-stop") => Command::DaemonStop,
        Some("daemon-status") => Command::DaemonStatus,
        Some("schedule") => Command::Schedule(args.by_ref().collect()),
        Some("watch") => Command::Watch(args.by_ref().collect()),
        Some("extraction") => Command::Extraction(args.by_ref().collect()),
        Some("rules") => Command::Rules(args.by_ref().collect()),
        Some("collection") => Command::Collection(args.by_ref().collect()),
        Some("media-items") => Command::MediaItems(args.by_ref().collect()),
        Some("serve") => {
            let port = text(&mut args)?.parse().map_err(|_| Error::Usage)?;
            let start = match args.next() {
                None => false,
                Some(flag) if flag == "--start" => true,
                _ => return Err(Error::Usage),
            };
            Command::Serve { port, start }
        }
        Some("extract") => Command::Extract {
            source: path_arg(args.next().ok_or(Error::Usage)?)?,
            dest: path_arg(args.next().ok_or(Error::Usage)?)?,
            options: extract_options(&mut args)?,
        },
        Some("download-temporary")
            if args.next().as_deref() == Some(std::ffi::OsStr::new("--output")) =>
        {
            Command::Temporary(path_arg(args.next().ok_or(Error::Usage)?)?)
        }
        Some("packages") => Command::Packages,
        Some("add-package" | "edit-package") => package(&mut args, verb == "edit-package")?,
        Some("status") => Command::Status,
        Some("events") => Command::Events,
        Some("limit") => {
            let rate = throttle::parse(&text(&mut args)?)?;
            let job = match args.next() {
                None => None,
                Some(flag) if flag == "--job" => Some(job_id(args.next().as_deref())?),
                _ => return Err(Error::Usage),
            };
            Command::Limit { rate, job }
        }
        Some("grab") => grab_cmd(&mut args)?,
        Some("list") => Command::List,
        Some("history") => {
            let rest: Vec<OsString> = args.by_ref().collect();
            if rest.is_empty() {
                Command::History
            } else if matches!(rest[0].to_str(), Some("policy" | "prune" | "redownload"))
                || rest[0].to_str().is_some_and(|s| s.starts_with("--"))
            {
                Command::HistoryQuery(rest)
            } else {
                return Err(Error::Usage);
            }
        }
        Some("profile") => Command::Profile(args.by_ref().collect()),
        Some("disk") => Command::Disk(args.by_ref().collect()),
        Some("troubleshoot") => Command::Troubleshoot(args.by_ref().collect()),
        Some("attention") => Command::Attention(args.by_ref().collect()),
        Some("logs") => Command::Logs(optional_id(&mut args)?),
        Some("forget") => Command::Forget(job_id(args.next().as_deref())?),
        Some("start") => start(&mut args)?,
        Some("pause") => Command::Pause(job_id(args.next().as_deref())?),
        Some("resume") => Command::Resume(job_id(args.next().as_deref())?),
        Some("retry") => Command::Retry(job_id(args.next().as_deref())?),
        Some("cancel") => Command::Cancel(job_id(args.next().as_deref())?),
        Some("mirror") => Command::Mirror(args.by_ref().collect()),
        _ => return Err(Error::Usage),
    };
    if args.next().is_some() {
        return Err(Error::Usage);
    }
    Ok(Args { root, command })
}

fn grab_cmd(args: &mut impl Iterator<Item = OsString>) -> Result<Command, Error> {
    let input = args.next().ok_or(Error::Usage)?;
    if let Some(raw) = input.to_str().filter(|s| s.contains("://")) {
        return remote_page(raw);
    }
    let input = if input == "-" {
        input.into()
    } else {
        path_arg(input)?
    };
    let (mut base, mut expand, mut selected, mut json) = (None, false, false, false);
    while let Some(flag) = args.next() {
        match flag.to_str() {
            Some("--base") if base.is_none() => {
                base = Some(queued_url(&text(args)?)?);
            }
            Some("--expand") if !expand => expand = true,
            Some("--selected") if !selected => selected = true,
            Some("--json") if !json => json = true,
            _ => return Err(Error::Usage),
        }
    }
    if selected && !expand {
        return Err(Error::Usage);
    }
    Ok(Command::Grab {
        input,
        base,
        expand,
        selected,
        json,
    })
}

fn text(args: &mut impl Iterator<Item = OsString>) -> Result<String, Error> {
    args.next()
        .and_then(|s| s.into_string().ok())
        .ok_or(Error::Usage)
}

fn package(args: &mut impl Iterator<Item = OsString>, edit: bool) -> Result<Command, Error> {
    let name = text(args)?;
    let mut rename = None;
    let mut folder = None;
    let mut priority = None;
    while let Some(flag) = args.next() {
        match flag.to_str() {
            Some("--name") if edit && rename.is_none() => rename = Some(text(args)?),
            Some("--folder") if folder.is_none() => {
                folder = Some(path_arg(args.next().ok_or(Error::Usage)?)?);
            }
            Some("--priority") if priority.is_none() => {
                priority = Some(text(args)?.parse().map_err(|_| Error::Usage)?);
            }
            _ => return Err(Error::Usage),
        }
    }
    if edit {
        if rename.is_none() && folder.is_none() && priority.is_none() {
            return Err(Error::Usage);
        }
        return Ok(Command::Edit {
            name,
            rename,
            folder,
            priority,
        });
    }
    Ok(Command::Package {
        name,
        folder: folder.unwrap_or_else(|| PathBuf::from(".")),
        priority: priority.unwrap_or_default(),
    })
}

fn path_arg(value: OsString) -> Result<PathBuf, Error> {
    let bytes = value.as_encoded_bytes();
    if bytes.is_empty() || bytes.starts_with(b"-") || bytes.contains(&0) {
        return Err(Error::Usage);
    }
    Ok(value.into())
}

fn number(value: &std::ffi::OsStr) -> Option<u64> {
    let text = value.to_str()?;
    if !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|&n| n > 0)
}

fn optional_id(args: &mut impl Iterator<Item = OsString>) -> Result<Option<u64>, Error> {
    args.next()
        .map(|id| job_id(Some(id.as_os_str())))
        .transpose()
}

fn job_id(value: Option<&std::ffi::OsStr>) -> Result<u64, Error> {
    value
        .and_then(number)
        .filter(|&n| i64::try_from(n).is_ok())
        .ok_or(Error::Id)
}

fn extract_options(
    args: &mut impl Iterator<Item = OsString>,
) -> Result<jd_download::archive::Options, Error> {
    use jd_download::archive::{Cleanup, Existing, Options};
    let mut options = Options::default();
    let mut existing = None;
    while let Some(flag) = args.next() {
        match flag.to_str() {
            Some("--password") => {
                let value = args.next().ok_or(Error::Usage)?;
                let value = value.into_string().map_err(|_| Error::Usage)?;
                if value.is_empty() {
                    return Err(Error::Usage);
                }
                options.passwords.push(value);
            }
            Some("--existing") if existing.is_none() => {
                existing = Some(match args.next().as_ref().and_then(|v| v.to_str()) {
                    Some("fail") => Existing::Fail,
                    Some("skip") => Existing::Skip,
                    Some("rename") => Existing::Rename,
                    _ => return Err(Error::Usage),
                });
            }
            Some("--delete-archive") if options.cleanup == Cleanup::Keep => {
                options.cleanup = Cleanup::DeleteArchive;
            }
            _ => return Err(Error::Usage),
        }
    }
    options.existing = existing.unwrap_or_default();
    Ok(options)
}

pub fn start(args: &mut impl Iterator<Item = OsString>) -> Result<Command, Error> {
    let mut jobs = None;
    let mut per_host = None;
    let mut connections = None;
    let mut extract = false;
    let mut defer = false;
    let mut network = [None; 4];
    while let Some(flag) = args.next() {
        let (slot, max) = match flag.to_str() {
            Some("--extract") if !extract => {
                extract = true;
                continue;
            }
            Some("--defer") if !defer => {
                defer = true;
                continue;
            }
            Some("--connections") if connections.is_none() => (&mut connections, 256),
            Some("--jobs") if jobs.is_none() => (&mut jobs, 256),
            Some("--per-host") if per_host.is_none() => (&mut per_host, 256),
            Some(name) => {
                let index = network_flag(name).ok_or(Error::Usage)?;
                let value = args.next().ok_or(Error::Usage)?;
                if network[index].is_some() {
                    return Err(Error::Usage);
                }
                network[index] = Some(
                    number(&value)
                        .filter(|&n| n <= NETWORK_LIMITS[index])
                        .ok_or(Error::Network)?,
                );
                continue;
            }
            None => return Err(Error::Usage),
        };
        let value = args.next().ok_or(Error::Usage)?;
        *slot = Some(number(&value).filter(|&n| n <= max).ok_or(Error::Limit)?);
    }
    let connections = connections.unwrap_or(1);
    if connections > 16 || jobs.unwrap_or(3) * connections > 256 {
        return Err(Error::Connections);
    }
    let (timeouts, retry) = network_settings(network)?;
    Ok(Command::Start {
        extract,
        defer,
        connections: usize::try_from(connections).map_err(|_| Error::Connections)?,
        jobs: usize::try_from(jobs.unwrap_or(3)).map_err(|_| Error::Limit)?,
        per_host: usize::try_from(per_host.or(jobs).unwrap_or(3)).map_err(|_| Error::Limit)?,
        timeouts,
        retry,
    })
}

const NETWORK_FLAGS: [&str; 4] = [
    "--connect-timeout",
    "--stall-timeout",
    "--retries",
    "--retry-window",
];
const NETWORK_LIMITS: [u64; 4] = [3600, 3600, 100, 86_400];

fn network_flag(name: &str) -> Option<usize> {
    NETWORK_FLAGS.iter().position(|&flag| flag == name)
}

fn network_settings(values: [Option<u64>; 4]) -> Result<(Timeouts, Policy), Error> {
    use std::time::Duration;
    let mut timeouts = Timeouts::default();
    let mut retry = backoff::policy();
    let [connect, stall, attempts, window] = values;
    if let Some(secs) = connect {
        timeouts.connect = Duration::from_secs(secs);
    }
    if let Some(secs) = stall {
        timeouts.stall = Duration::from_secs(secs);
    }
    if let Some(count) = attempts {
        retry.max_attempts = u32::try_from(count).map_err(|_| Error::Network)?;
    }
    if let Some(secs) = window {
        retry.max_elapsed = Duration::from_secs(secs);
    }
    Ok((timeouts, retry))
}

fn remote_page(raw: &str) -> Result<Command, Error> {
    if let Ok(parsed) = Url::parse(raw)
        && !raw.contains('\\')
        && !raw.chars().any(|c| c.is_control() || c.is_whitespace())
        && (jd_download::pixeldrain::parse_target(&parsed).is_some()
            || jd_download::filester::is_folder(&parsed)
            || jd_download::filester::is_file(&parsed)
            || jd_download::cyberfile::is_supported(&parsed)
            || jd_download::googledrive::is_supported(&parsed)
            || jd_download::mediafire::is_supported(&parsed)
            || jd_download::k2s::is_supported(&parsed)
            || jd_download::turbobit::is_supported(&parsed)
            || jd_download::xfs::is_supported(&parsed)
            || jd_download::kvs::is_file(&parsed)
            || jd_download::streamcash::is_file(&parsed)
            || jd_download::rapidgator::is_file(&parsed)
            || jd_download::templates::is_file(&parsed)
            || jd_download::hosts::is_file(&parsed))
    {
        return Ok(Command::RemotePage(parsed));
    }
    let url = queued_url(raw)?;
    if !jd_download::gofile::is_share(&url)
        && !jd_download::grab::is_album(&url)
        && !jd_download::grab::is_file_page(&url)
    {
        return Err(Error::Usage);
    }
    Ok(Command::RemotePage(url))
}

fn queued_url(raw: &str) -> Result<Url, Error> {
    let (_, rest) = raw.split_once("://").ok_or(Error::Url)?;
    let authority = rest.split('/').next().ok_or(Error::Url)?;
    if rest
        .split('/')
        .any(|part| matches!(part, "." | ".." | "%2e" | "%2E" | "%2e%2e" | "%2E%2E"))
    {
        return Err(Error::Url);
    }
    if authority.is_empty()
        || authority.contains('@')
        || raw.contains('\\')
        || raw.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(Error::Url);
    }
    let url = Url::parse(raw).map_err(|_| Error::Url)?;
    if let Some(canon) = jd_download::rapidgator::canonical(&url) {
        return Ok(canon);
    }
    if !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::Url);
    }
    if url.query().is_some() {
        if let Some(canon) = jd_download::googledrive::canonical(&url) {
            return Ok(canon);
        }
        if let Some(canon) = jd_download::mediafire::canonical(&url) {
            return Ok(canon);
        }
        if let Some(canon) = jd_download::templates::canonical(&url) {
            return Ok(canon);
        }
        if let Some(canon) = jd_download::hosts::canonical(&url) {
            return Ok(canon);
        }
        return Err(Error::Url);
    }
    Ok(url)
}

pub fn registry() -> Result<Registry, Error> {
    let mut plugins = Registry::default();
    plugins.register(Box::new(Direct)).map_err(|_| Error::Url)?;
    Ok(plugins)
}

fn add(source: Source, args: &mut impl Iterator<Item = OsString>) -> Result<Command, Error> {
    let mut package = None;
    let mut output = None;
    let mut digest = None;
    while let Some(flag) = args.next() {
        let value = args.next().ok_or(Error::Usage)?;
        match flag.to_str() {
            Some("--package") if package.is_none() => {
                package = Some(value.into_string().map_err(|_| Error::Usage)?);
            }
            Some("--output") if output.is_none() => {
                let path = path_arg(value)?;
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .ok_or(Error::Output)?;
                if !path
                    .as_os_str()
                    .as_encoded_bytes()
                    .ends_with(name.as_bytes())
                    || validate_name(name).is_err()
                {
                    return Err(Error::Output);
                }
                output = Some(path);
            }
            Some("--sha256") if digest.is_none() => {
                let hex = value.to_str().ok_or(Error::Digest)?;
                digest = Some(
                    hex.to_ascii_lowercase()
                        .parse()
                        .map_err(|_| Error::Digest)?,
                );
            }
            _ => return Err(Error::Usage),
        }
    }
    if let Source::Url(url) = &source {
        let plan = registry()?
            .resolve(url, &CancelToken::default())
            .map_err(|_| Error::Url)?;
        if output.is_none() && !jd_download::grab::is_file_page(url) {
            output = Some(plan.filename.ok_or(Error::Filename)?.into());
        }
        return Ok(Command::Add {
            source: Source::Url(plan.url),
            output,
            digest,
            package,
        });
    }
    Ok(Command::Add {
        source,
        output,
        package,
        digest,
    })
}

pub struct Meter {
    id: u64,
    total: u64,
    progress: Option<jd_download::progress::Progress>,
    started: std::time::Instant,
    next: std::time::Duration,
}
impl Meter {
    pub fn new(id: u64, total: u64, offset: u64) -> Self {
        Self {
            id,
            total,
            progress: jd_download::progress::Progress::new(
                offset,
                Some(total),
                std::time::Duration::ZERO,
            )
            .ok(),
            started: std::time::Instant::now(),
            next: std::time::Duration::ZERO,
        }
    }
    pub fn update(&mut self, bytes: u64) {
        let Some(progress) = &mut self.progress else {
            return;
        };
        let now = self.started.elapsed();
        if progress.record(bytes, now).is_err() {
            return;
        }
        let status = progress.snapshot();
        if now < self.next && status.position != self.total {
            return;
        }
        self.next = now + std::time::Duration::from_millis(250);
        let eta = status
            .eta
            .map_or_else(|| String::from("--"), |t| format!("{}s", t.as_secs()));
        eprintln!(
            "job {}: {}/{} bytes ({} B/s, ETA {eta})",
            self.id,
            status.position,
            self.total,
            status.bytes_per_second.unwrap_or_default()
        );
    }
}

fn promote(args: &mut impl Iterator<Item = OsString>) -> Result<Command, Error> {
    let selection = text(args)?;
    let package = match args.next() {
        None => None,
        Some(flag) if flag == "--package" => Some(text(args)?),
        _ => return Err(Error::Usage),
    };
    Ok(Command::Promote { selection, package })
}
