use crate::{
    Error,
    commands::{Args, Command, Meter},
    length, reserve,
};
use http::{HeaderMap, header};
use jd_download::{
    backoff,
    catalog::{Catalog, Job, State},
    integrity::HashWriter,
    parallel::{self, Task},
    rangeget, reconcile,
    scheduler::HostKey,
    session::Session,
    signals::{self, Signal},
    validators::Validator,
};
use jd_form::cancel::{CancelToken, Cancellable};
use std::{
    collections::HashMap,
    fs::{self, File, TryLockError},
    io::{self, Read},
    path::{Path, PathBuf},
};
use url::Url;

type Result<T = ()> = std::result::Result<T, Error>;

fn directory(path: &Path) -> Result<PathBuf> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(path)?;
    if !path.symlink_metadata()?.is_dir() {
        return Err(Error::Path);
    }
    let canonical = path.canonicalize()?;
    #[cfg(windows)]
    if let Some(std::path::Component::Prefix(prefix)) = canonical.components().next()
        && matches!(prefix.kind(), std::path::Prefix::VerbatimDisk(_))
    {
        let plain = PathBuf::from(
            canonical
                .to_str()
                .ok_or(Error::Path)?
                .trim_start_matches(r"\\?\"),
        );
        if plain.canonicalize()? != canonical {
            return Err(Error::Path);
        }
        return Ok(plain);
    }
    Ok(canonical)
}

fn control(command: &Command) -> Option<(u64, Signal)> {
    match command {
        Command::Pause(id) => Some((*id, Signal::Pause)),
        Command::Cancel(id) => Some((*id, Signal::Cancel)),
        _ => None,
    }
}

pub async fn run(args: Args) -> Result {
    let root = directory(&args.root)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("queue.lock"))?;
    match lock.try_lock() {
        Ok(()) => (),
        Err(TryLockError::Error(e)) => return Err(e.into()),
        Err(TryLockError::WouldBlock) => {
            let (id, signal) =
                control(&args.command).ok_or_else(|| io::Error::other("queue busy"))?;
            signals::send(&root.join(id.to_string()), signal)?;
            println!("{id} {signal:?} requested");
            return Ok(());
        }
    }
    let catalog = Catalog::open(&root.join("catalog.db")).await?;
    let mut jobs = catalog.list().await?;
    for job in &mut jobs {
        let dir = directory(&root.join(job.id.0.to_string()))?;
        recover(&catalog, job, &dir).await?;
    }
    match args.command {
        Command::Add {
            url,
            output,
            digest,
        } => {
            let slot = reserve(&output)?;
            if slot.path().starts_with(root.canonicalize()?) {
                return Err(Error::Path);
            }
            let job = catalog.add(&url, slot.path(), digest).await?;
            directory(&root.join(job.id.0.to_string()))?;
            println!("{} Queued {}", job.id.0, job.output.display());
        }
        Command::List => {
            for job in jobs {
                println!("{} {:?} {}", job.id.0, job.state, job.output.display());
            }
        }
        Command::Start {
            jobs: limit,
            per_host,
        } => start(&root, &catalog, jobs, limit, per_host).await?,
        command => {
            let (id, to) = match command {
                Command::Pause(id) => (id, State::Paused),
                Command::Cancel(id) => (id, State::Cancelled),
                Command::Resume(id) => (id, State::Queued),
                _ => return Err(Error::Usage),
            };
            let job = jobs
                .iter()
                .find(|j| j.id.0 == id)
                .ok_or_else(|| io::Error::other("unknown job"))?;
            catalog.transition(job.id, job.state, to).await?;
            println!("{id} {to:?}");
        }
    }
    Ok(())
}

fn requested(dir: &Path) -> io::Result<Option<State>> {
    Ok(signals::pending(dir)?.map(|s| match s {
        Signal::Pause => State::Paused,
        Signal::Cancel => State::Cancelled,
    }))
}

async fn recover(catalog: &Catalog, job: &mut Job, dir: &Path) -> Result {
    let signal = requested(dir)?;
    let to = match job.state {
        State::Running => {
            match reconcile::inspect(dir, &job.output, job.digest, &CancelToken::default()) {
                Ok(true) => State::Completed,
                Ok(false) => signal.unwrap_or(State::Queued),
                Err(_) => State::Failed,
            }
        }
        State::Queued | State::Paused => signal.unwrap_or(job.state),
        _ => job.state,
    };
    if to != job.state {
        catalog.transition(job.id, job.state, to).await?;
        job.state = to;
    }
    if signal.is_some() {
        signals::clear(dir)?;
    }
    Ok(())
}

async fn start(
    root: &Path,
    catalog: &Catalog,
    jobs: Vec<Job>,
    limit: usize,
    per_host: usize,
) -> Result {
    let mut hosts = HashMap::new();
    let mut tasks = Vec::new();
    for job in jobs.into_iter().filter(|j| j.state == State::Queued) {
        let url = Url::parse(&job.url).map_err(|_| Error::Url)?;
        let name = url
            .host_str()
            .ok_or(Error::Url)?
            .trim_end_matches('.')
            .to_owned();
        let key = HostKey(hosts.len() as u64);
        let host = *hosts.entry(name).or_insert(key);
        catalog
            .transition(job.id, State::Queued, State::Running)
            .await?;
        tasks.push(Task {
            job: job.id,
            host,
            value: job,
        });
    }
    let results = parallel::run(tasks, limit, per_host, |job, token| {
        let dir = root.join(job.id.0.to_string());
        execute(&job, &dir, &token)
    })?;
    let mut failed = false;
    for (id, outcome) in results {
        let dir = root.join(id.0.to_string());
        let state = match outcome {
            Ok(()) => State::Completed,
            Err(e) => {
                if let Some(to) = requested(&dir)? {
                    to
                } else {
                    failed = true;
                    eprintln!("job {}: {e}", id.0);
                    State::Failed
                }
            }
        };
        catalog.transition(id, State::Running, state).await?;
        signals::clear(&dir)?;
        println!("{} {state:?}", id.0);
    }
    if failed {
        return Err(Error::Failed);
    }
    Ok(())
}

struct Measured<'a> {
    body: Box<dyn Read + Send>,
    meter: &'a mut Meter,
}
impl Read for Measured<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.body.read(buf)?;
        if n != 0 {
            self.meter.update(n as u64);
        }
        Ok(n)
    }
}

fn execute(job: &Job, dir: &Path, token: &CancelToken) -> Result {
    let _watch = signals::watch(dir, token.clone())?;
    if reconcile::inspect(dir, &job.output, job.digest, token)? {
        return Ok(());
    }
    let slot = reserve(&job.output)?;
    if slot.path() != job.output {
        return Err(Error::Path);
    }
    let mut session = Session::new()?;
    let mut get = |headers: &HeaderMap| backoff::get(token, || session.get(&job.url, headers));
    let response = get(&HeaderMap::new())?;
    let total = length(&response)?;
    if total > 0
        && let Some(digest) = job.digest
        && response
            .headers()
            .get(header::ACCEPT_RANGES)
            .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"bytes"))
        && let Ok(validator) = Validator::capture(response.status(), response.headers())
    {
        drop(response);
        reconcile::record(dir, total, digest)?;
        let input = rangeget::Input {
            job: job.id,
            dir,
            total,
            digest,
            validator,
            reservation: slot,
            token,
        };
        let mut meter = None;
        let published = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()?
            .block_on(rangeget::run(input, |headers| {
                let start = headers[header::RANGE]
                    .to_str()
                    .ok()
                    .and_then(|s| s.strip_prefix("bytes="))
                    .and_then(|s| s.split_once('-'))
                    .and_then(|(s, _)| s.parse::<u64>().ok())
                    .ok_or(io::ErrorKind::InvalidInput)?;
                let (base, progress) =
                    meter.get_or_insert_with(|| (start, Meter::new(job.id.0, total, start)));
                progress.update(start - *base);
                *base = start;
                get(headers)
            }))?;
        if let Some((base, mut progress)) = meter {
            progress.update(total - base);
        }
        if published.cleanup.is_err() {
            eprintln!("job {}: checkpoint cleanup failed", job.id.0);
        }
    } else {
        let mut meter = Meter::new(job.id.0, total, 0);
        let body = Measured {
            body: response.into_body(),
            meter: &mut meter,
        };
        let mut writer = HashWriter::new(slot.stage(total)?);
        io::copy(&mut Cancellable::new(body, token.clone()), &mut writer)?;
        let (stage, digest) = writer.complete(total, job.digest)?;
        reconcile::record(dir, total, digest)?;
        if token.is_cancelled() || signals::pending(dir)?.is_some() {
            return Err(io::Error::other("transfer stopped").into());
        }
        stage.publish()?;
    }
    Ok(())
}
