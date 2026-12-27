use crate::{
    Error,
    diagnostics::{Category, Failure},
};
use jd_download::{
    bunkr,
    checkpoint::JobId,
    filester, gofile, pixeldrain,
    waits::{self, Deferral, Index, Provider, Scope, Wait, Waits},
};
use std::{
    collections::HashMap,
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use url::Url;

#[derive(Default)]
pub struct Hints(Mutex<HashMap<JobId, Duration>>);

impl Hints {
    pub fn record(&self, job: JobId, delay: Duration) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(job, delay);
    }

    fn take(&self, job: JobId) -> Option<Duration> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&job)
    }
}

fn host(url: &str) -> Option<String> {
    jd_download::providers::scheduling_host(&Url::parse(url).ok()?).map(str::to_owned)
}

fn provider(url: &Url) -> Provider {
    let route = jd_download::providers::classify(url);
    if route.backend == jd_download::providers::Backend::Native
        && route.kind == jd_download::providers::LinkKind::File
    {
        route.provider
    } else {
        Provider::Direct
    }
}

fn bunkr_page(error: &Error) -> bool {
    let inner = match error {
        Error::Io(e) | Error::PageRequest(e) => e.get_ref(),
        _ => None,
    };
    inner
        .and_then(|e| e.downcast_ref::<bunkr::Failure>())
        .is_some_and(|f| matches!(f, bunkr::Failure::Maintenance | bunkr::Failure::Disabled))
}

fn provider_wait(error: &Error) -> Option<Deferral> {
    match error {
        Error::GoFile(gofile::Error::RateLimited) => Some(waits::retry()),
        Error::GoFile(gofile::Error::Throttled(wait)) => {
            Some(waits::with_retry_after(waits::retry(), Some(*wait)))
        }
        Error::Pixeldrain(pixeldrain::Error::RateLimited) => Some(waits::temporary()),
        Error::Pixeldrain(pixeldrain::Error::Blocked) => Some(waits::host_blocked()),
        Error::Filester(filester::Error::RateLimited) => waits::status(Provider::Filester, 429),
        Error::Cyberfile(e) => cyberfile_wait(*e),
        Error::GoogleDrive(e) => googledrive_wait(*e),
        Error::Mediafire(e) => mediafire_wait(*e),
        Error::K2s(e) => k2s_wait(*e),
        Error::Turbobit(e) => turbobit_wait(*e),
        Error::Rapidgator(e) => rapidgator_wait(*e),
        Error::Xfs(e) => xfs_wait(*e),
        Error::Kvs(e) => e.wait().map(|wait| Deferral {
            cause: waits::Cause::FileUnavailable,
            wait,
        }),
        Error::Streamcash(e) => e.wait().map(|wait| Deferral {
            cause: waits::Cause::FileUnavailable,
            wait,
        }),
        Error::Templates(e) => e.wait().map(|wait| Deferral {
            cause: waits::Cause::FileUnavailable,
            wait,
        }),
        Error::Hosts(e) => hosts_wait(*e),
        Error::Io(e) | Error::PageRequest(e) if !bunkr_page(error) => {
            crate::diagnostics::provider_error(e)
                .as_ref()
                .and_then(provider_wait)
        }
        _ if bunkr_page(error) => Some(waits::maintenance()),
        _ => None,
    }
}

fn cyberfile_wait(error: jd_download::cyberfile::Error) -> Option<Deferral> {
    use jd_download::cyberfile::Error as Cyberfile;
    let cause = match error {
        Cyberfile::RateLimited(_) => waits::Cause::HostUnavailable,
        Cyberfile::Unavailable(_) => waits::Cause::FileUnavailable,
        _ => return None,
    };
    error.wait().map(|wait| Deferral { cause, wait })
}

fn hosts_wait(error: jd_download::hosts::Error) -> Option<Deferral> {
    use jd_download::hosts::Error as Ho;
    let cause = match error {
        Ho::RateLimited(_) => waits::Cause::HostUnavailable,
        Ho::Unavailable(_) => waits::Cause::FileUnavailable,
        _ => return None,
    };
    error.wait().map(|wait| Deferral { cause, wait })
}

fn xfs_wait(error: jd_download::xfs::Error) -> Option<Deferral> {
    use jd_download::xfs::Error as Xfs;
    let cause = match error {
        Xfs::RateLimited(_) => waits::Cause::HostUnavailable,
        Xfs::Unavailable(_) => waits::Cause::FileUnavailable,
        _ => return None,
    };
    error.wait().map(|wait| Deferral { cause, wait })
}

fn googledrive_wait(error: jd_download::googledrive::Error) -> Option<Deferral> {
    use jd_download::googledrive::Error as Drive;
    match error {
        Drive::Quota(secs) => Some(Deferral {
            cause: waits::Cause::FileUnavailable,
            wait: Duration::from_secs(secs.max(1)),
        }),
        Drive::RateLimited(secs) => Some(Deferral {
            cause: waits::Cause::HostUnavailable,
            wait: Duration::from_secs(secs.max(1)),
        }),
        _ => None,
    }
}

fn mediafire_wait(error: jd_download::mediafire::Error) -> Option<Deferral> {
    use jd_download::mediafire::Error as Mediafire;
    match error {
        Mediafire::RateLimited(secs) => Some(Deferral {
            cause: waits::Cause::HostUnavailable,
            wait: Duration::from_secs(secs.max(1)),
        }),
        Mediafire::Unavailable(secs) => Some(Deferral {
            cause: waits::Cause::FileUnavailable,
            wait: Duration::from_secs(secs.max(1)),
        }),
        _ => None,
    }
}

fn k2s_wait(error: jd_download::k2s::Error) -> Option<Deferral> {
    use jd_download::k2s::Error as K2s;
    let cause = match error {
        K2s::RateLimited(_) => waits::Cause::HostUnavailable,
        K2s::Unavailable(_) => waits::Cause::FileUnavailable,
        _ => return None,
    };
    error.wait_seconds().map(|s| Deferral {
        cause,
        wait: Duration::from_secs(s),
    })
}

fn turbobit_wait(error: jd_download::turbobit::Error) -> Option<Deferral> {
    use jd_download::turbobit::Error as Turbobit;
    let cause = match error {
        Turbobit::RateLimited(_) => waits::Cause::HostUnavailable,
        Turbobit::Unavailable(_) => waits::Cause::FileUnavailable,
        _ => return None,
    };
    error.wait_seconds().map(|s| Deferral {
        cause,
        wait: Duration::from_secs(s),
    })
}

fn rapidgator_wait(error: jd_download::rapidgator::Error) -> Option<Deferral> {
    use jd_download::rapidgator::Error as Rapidgator;
    let cause = match error {
        Rapidgator::RateLimited(_) => waits::Cause::HostUnavailable,
        Rapidgator::Unavailable(_) => waits::Cause::FileUnavailable,
        _ => return None,
    };
    error.wait().map(|wait| Deferral { cause, wait })
}

#[must_use]
pub fn deferral(url: &str, error: &Error, retry_after: Option<Duration>) -> Option<Deferral> {
    if let Some(wait) = provider_wait(error) {
        return Some(waits::with_retry_after(wait, retry_after));
    }
    let failure = Failure::classify(error);
    let status = failure
        .detail
        .strip_prefix("http-")
        .and_then(|code| code.parse::<u16>().ok());
    match (failure.category, status) {
        (_, Some(code)) => {
            let provider = Url::parse(url).map_or(Provider::Direct, |u| provider(&u));
            waits::status(provider, code).map(|d| waits::with_retry_after(d, retry_after))
        }
        (Category::Network, None) if failure.detail == "retry" => Some(waits::unknown_io()),
        (Category::Network, None) => Some(waits::network()),
        _ => None,
    }
}

type Stamp = (PathBuf, std::time::SystemTime, u64);

static INDEX: Mutex<Option<(Stamp, Arc<Index>)>> = Mutex::new(None);

fn index(root: &Path) -> Result<Option<Arc<Index>>, Error> {
    let path = root.join(waits::FILE);
    let meta = match std::fs::metadata(&path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let stamp = (path, meta.modified()?, meta.len());
    let mut cached = INDEX.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((key, index)) = cached.as_ref()
        && *key == stamp
    {
        return Ok(Some(Arc::clone(index)));
    }
    let index = Arc::new(Index::new(&Waits::load(root).map_err(io::Error::other)?));
    *cached = Some((stamp, Arc::clone(&index)));
    Ok(Some(index))
}

pub fn blocked(root: &Path, job: JobId, url: &str) -> Result<Option<Wait>, Error> {
    let Some(index) = index(root)? else {
        return Ok(None);
    };
    let host = host(url).unwrap_or_default();
    Ok(index.blocking(job.0, &host, waits::now_ms()).cloned())
}

#[must_use]
pub fn server_wait(error: &Error, retry_after: Option<Duration>) -> Option<Duration> {
    let provider_deadline = match error {
        Error::GoFile(gofile::Error::Throttled(wait)) => Some(*wait),
        Error::Xfs(_)
        | Error::Kvs(_)
        | Error::Streamcash(_)
        | Error::Templates(_)
        | Error::Hosts(_)
        | Error::Rapidgator(_)
        | Error::K2s(_)
        | Error::Turbobit(_)
        | Error::GoogleDrive(_)
        | Error::Mediafire(_)
        | Error::Io(_) => provider_wait(error).map(|d| d.wait),
        _ => None,
    };
    match (provider_deadline, retry_after) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
    .filter(|d| !d.is_zero())
}

pub fn defer_with_server(
    root: &Path,
    job: JobId,
    url: &str,
    deferral: Deferral,
    server_wait: Option<Duration>,
    detail: &str,
) -> Result<Wait, Error> {
    let host = host(url).unwrap_or_default();
    Waits::update(root, |list| {
        list.defer_with_server_deadline(
            job.0,
            &host,
            deferral,
            server_wait,
            detail,
            waits::now_ms(),
        )
    })
    .map_err(|e| io::Error::other(e).into())
}

pub fn settle(root: &Path, job: JobId) -> Result<(), Error> {
    if root.join(waits::FILE).exists() {
        Waits::update(root, |list| list.clear_job(job.0)).map_err(io::Error::other)?;
    }
    Ok(())
}

pub fn retry_now(root: &Path, job: JobId) -> Result<waits::ClearJobResult, Error> {
    if !root.join(waits::FILE).exists() {
        return Ok(waits::ClearJobResult::None);
    }
    Waits::update(root, |list| list.clear_eligible_job(job.0, waits::now_ms()))
        .map_err(|e| io::Error::other(e).into())
}

pub fn release(root: &Path, job: JobId, state: jd_download::catalog::State) -> Result<bool, Error> {
    let result = retry_now(root, job)?;
    Ok(matches!(result, waits::ClearJobResult::Cleared)
        && state == jd_download::catalog::State::Queued)
}

pub fn next_due(root: &Path) -> Result<Option<Duration>, Error> {
    if !root.join(waits::FILE).exists() {
        return Ok(None);
    }
    let list = Waits::load(root).map_err(io::Error::other)?;
    Ok(list.next_due(waits::now_ms()))
}

#[must_use]
pub fn line(job: JobId, wait: &Wait) -> String {
    format!(
        "{} Waiting {} {}s",
        job.0,
        wait.cause.name(),
        wait.remaining(waits::now_ms()).as_secs()
    )
}

pub fn take_hint(hints: &Hints, job: JobId) -> Option<Duration> {
    hints.take(job)
}

pub enum Request {
    List { json: bool },
    Clear(Clear),
}

pub enum Clear {
    Job(u64),
    Host(String),
    All,
}

pub fn parse_command(args: &[OsString]) -> Result<Option<(Option<PathBuf>, Request)>, Error> {
    let mut idx = 0;
    let mut state = None;
    if args.first().is_some_and(|a| a == "--state") {
        state = Some(PathBuf::from(args.get(1).ok_or(Error::Usage)?));
        idx = 2;
    }
    if args.get(idx).is_none_or(|a| a != "waits") {
        return Ok(None);
    }
    let rest: Vec<&str> = args[idx + 1..]
        .iter()
        .map(|a| a.to_str().ok_or(Error::Usage))
        .collect::<Result<_, _>>()?;
    let request = match rest.as_slice() {
        [] => Request::List { json: false },
        ["--json"] => Request::List { json: true },
        ["clear", "--all"] => Request::Clear(Clear::All),
        ["clear", "--host", host] if !host.is_empty() => {
            Request::Clear(Clear::Host((*host).to_owned()))
        }
        ["clear", id] => Request::Clear(Clear::Job(
            id.parse().ok().filter(|n| *n > 0).ok_or(Error::Usage)?,
        )),
        _ => return Err(Error::Usage),
    };
    Ok(Some((state, request)))
}

fn json(wait: &Wait, now: u64) -> serde_json::Value {
    let (kind, value) = match &wait.scope {
        Scope::Host(h) => ("host", serde_json::json!(h)),
        Scope::Job(j) => ("job", serde_json::json!(j)),
    };
    serde_json::json!({
        "scope": kind,
        "target": value,
        "cause": wait.cause.name(),
        "remaining_secs": wait.remaining(now).as_secs(),
        "until_ms": wait.until_ms,
        "detail": wait.detail,
        "retries": wait.retries,
    })
}

pub fn run_command(root: &Path, request: Request) -> Result<(), Error> {
    let now = waits::now_ms();
    match request {
        Request::List { json: as_json } => {
            let list = Waits::load(root).map_err(io::Error::other)?;
            let active: Vec<&Wait> = list
                .entries()
                .iter()
                .filter(|w| !w.remaining(now).is_zero() || w.retries > 0)
                .collect();
            if as_json {
                let rows: Vec<_> = active.iter().map(|w| json(w, now)).collect();
                println!(
                    "{}",
                    serde_json::json!({ "version": waits::VERSION, "waits": rows })
                );
                return Ok(());
            }
            for wait in active {
                let target = match &wait.scope {
                    Scope::Host(h) => format!("host {h}"),
                    Scope::Job(j) => format!("job {j}"),
                };
                println!(
                    "{target} {} {}s retries={} {}",
                    wait.cause.name(),
                    wait.remaining(now).as_secs(),
                    wait.retries,
                    wait.detail
                );
            }
        }
        Request::Clear(clear) => {
            if !root.join(waits::FILE).exists() {
                println!("0");
                return Ok(());
            }
            let cleared = Waits::update(root, |list| match &clear {
                Clear::All => list.clear_all(),
                Clear::Host(h) => usize::from(list.clear_host(h)),
                Clear::Job(j) => usize::from(list.clear_job(*j)),
            })
            .map_err(io::Error::other)?;
            println!("{cleared}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::StatusCode;
    use jd_download::waits::Cause;

    fn cause(url: &str, error: &Error) -> Option<(Cause, u64)> {
        deferral(url, error, None).map(|d| (d.cause, d.wait.as_secs()))
    }

    #[test]
    fn maps_rust_failures_to_java_wait_results() {
        let direct = "https://files.example.test/a.bin";
        let bunkr = "https://bunkr.cr/f/abcdef";
        let status = |code| Error::Status(StatusCode::from_u16(code).unwrap_or_default());
        assert_eq!(
            cause(direct, &status(503)),
            Some((Cause::FileUnavailable, 900))
        );
        assert_eq!(
            cause(direct, &status(429)),
            Some((Cause::HostUnavailable, 300))
        );
        assert_eq!(cause(direct, &status(404)), None);
        assert_eq!(cause(direct, &status(403)), None);
        assert_eq!(
            cause(bunkr, &status(503)),
            Some((Cause::FileUnavailable, 120))
        );
        assert_eq!(
            cause(bunkr, &status(403)),
            Some((Cause::FileUnavailable, 600))
        );
        assert_eq!(
            cause(bunkr, &status(502)),
            Some((Cause::HostUnavailable, 60))
        );
        assert_eq!(
            cause(direct, &Error::Get(io::ErrorKind::ConnectionRefused)),
            Some((Cause::Connection, 15))
        );
        assert_eq!(
            cause(direct, &Error::GoFile(gofile::Error::RateLimited)),
            Some((Cause::Retry, 0))
        );
        assert_eq!(
            cause(direct, &Error::Pixeldrain(pixeldrain::Error::Blocked)),
            Some((Cause::HostUnavailable, 1800))
        );
        assert_eq!(
            cause(direct, &Error::Filester(filester::Error::RateLimited)),
            Some((Cause::HostUnavailable, 60))
        );
        assert_eq!(
            cause(
                direct,
                &Error::Pixeldrain(pixeldrain::Error::CaptchaRequired)
            ),
            None
        );
        assert_eq!(
            cause(
                direct,
                &Error::Io(io::Error::other(bunkr::Failure::Maintenance))
            ),
            Some((Cause::FileUnavailable, 7200))
        );
        assert_eq!(
            cause(
                direct,
                &Error::Io(io::Error::other(
                    jd_download::cyberfile::Error::RateLimited(122)
                ))
            ),
            Some((Cause::HostUnavailable, 122))
        );
        assert_eq!(
            cause(
                direct,
                &Error::Cyberfile(jd_download::cyberfile::Error::Unavailable(3600))
            ),
            Some((Cause::FileUnavailable, 3600))
        );
        let hinted = deferral(direct, &status(503), Some(Duration::from_hours(2)));
        assert_eq!(hinted.map(|d| d.wait), Some(Duration::from_hours(2)));
    }
}
