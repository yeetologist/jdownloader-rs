use jd_download::{integrity::Digest, publish::validate_name};
use std::{ffi::OsString, path::PathBuf};
use url::Url;

pub const USAGE: &str = "Usage: jd-cli [--state DIR] add URL [--output PATH] [--sha256 HEX]
       jd-cli [--state DIR] list
       jd-cli [--state DIR] start [--jobs N] [--per-host N]
       jd-cli [--state DIR] pause ID
       jd-cli [--state DIR] resume ID
       jd-cli [--state DIR] cancel ID";

pub struct Args {
    pub root: PathBuf,
    pub command: Command,
}

pub enum Command {
    Add {
        url: String,
        output: PathBuf,
        digest: Option<Digest>,
    },
    List,
    Start {
        jobs: usize,
        per_host: usize,
    },
    Pause(u64),
    Resume(u64),
    Cancel(u64),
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
        Some("add") => add(&mut args)?,
        Some("list") => Command::List,
        Some("start") => start(&mut args)?,
        Some("pause") => Command::Pause(job_id(args.next().as_deref())?),
        Some("resume") => Command::Resume(job_id(args.next().as_deref())?),
        Some("cancel") => Command::Cancel(job_id(args.next().as_deref())?),
        _ => return Err(Error::Usage),
    };
    if args.next().is_some() {
        return Err(Error::Usage);
    }
    Ok(Args { root, command })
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

fn job_id(value: Option<&std::ffi::OsStr>) -> Result<u64, Error> {
    value
        .and_then(number)
        .filter(|&n| i64::try_from(n).is_ok())
        .ok_or(Error::Id)
}

fn start(args: &mut impl Iterator<Item = OsString>) -> Result<Command, Error> {
    let mut jobs = None;
    let mut per_host = None;
    while let Some(flag) = args.next() {
        let slot = match flag.to_str() {
            Some("--jobs") if jobs.is_none() => &mut jobs,
            Some("--per-host") if per_host.is_none() => &mut per_host,
            _ => return Err(Error::Usage),
        };
        let value = args.next().ok_or(Error::Usage)?;
        *slot = Some(number(&value).filter(|&n| n <= 256).ok_or(Error::Limit)?);
    }
    Ok(Command::Start {
        jobs: usize::try_from(jobs.unwrap_or(3)).map_err(|_| Error::Limit)?,
        per_host: usize::try_from(per_host.unwrap_or(1)).map_err(|_| Error::Limit)?,
    })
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
    if !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::Url);
    }
    Ok(url)
}

fn filename(url: &Url) -> Result<PathBuf, Error> {
    let leaf = url
        .path_segments()
        .and_then(|mut segments| segments.next_back())
        .ok_or(Error::Filename)?;
    let mut bytes = leaf.bytes();
    let mut decoded = Vec::with_capacity(leaf.len());
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let mut digit = || {
                bytes
                    .next()
                    .and_then(|b| char::from(b).to_digit(16))
                    .ok_or(Error::Filename)
            };
            decoded.push(u8::try_from(digit()? * 16 + digit()?).map_err(|_| Error::Filename)?);
        } else {
            decoded.push(byte);
        }
    }
    let name = String::from_utf8(decoded).map_err(|_| Error::Filename)?;
    if name.starts_with(['.', '-']) || name.contains('%') || validate_name(&name).is_err() {
        return Err(Error::Filename);
    }
    Ok(name.into())
}

fn add(args: &mut impl Iterator<Item = OsString>) -> Result<Command, Error> {
    let raw = args.next().ok_or(Error::Usage)?;
    let url = queued_url(raw.to_str().ok_or(Error::Url)?)?;
    let mut output = None;
    let mut digest = None;
    while let Some(flag) = args.next() {
        let value = args.next().ok_or(Error::Usage)?;
        match flag.to_str() {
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
    let output = match output {
        Some(path) => path,
        None => filename(&url)?,
    };
    Ok(Command::Add {
        url: url.into(),
        output,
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
