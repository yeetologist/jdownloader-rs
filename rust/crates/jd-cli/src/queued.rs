use crate::{
    Error,
    commands::{self, Args, Command, Source},
    reserve, transfer,
};
use jd_download::{
    catalog::{Catalog, Job, State},
    checkpoint::JobId,
    direct::Inbox,
    grab,
    integrity::Digest,
    monitor::{self, Monitor},
    packages::{Package, Packages},
    parallel::{self, Task},
    reconcile,
    scheduler::HostKey,
    signals::{self, Signal},
    throttle::{self, Limits},
};
use jd_form::cancel::CancelToken;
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
    match &args.command {
        Command::Status => print!("{}", monitor::status(&root)?),
        Command::Events => print!("{}", monitor::events(&root)?),
        Command::Limit { job, rate } => throttle::set(&root, job.map(JobId), *rate)?,
        _ => return locked(&root, args.command).await,
    }
    Ok(())
}

async fn locked(root: &Path, command: Command) -> Result {
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("queue.lock"))?;
    match lock.try_lock() {
        Ok(()) => (),
        Err(TryLockError::Error(e)) => return Err(e.into()),
        Err(TryLockError::WouldBlock) => {
            let (id, signal) = control(&command).ok_or_else(|| io::Error::other("queue busy"))?;
            signals::send(&root.join(id.to_string()), signal)?;
            println!("{id} {signal:?} requested");
            return Ok(());
        }
    }
    match command {
        Command::BunkrPage(url) => {
            let text = fetch_page(&url)?;
            return collect(root, page_links(&url, &text)?).await;
        }
        Command::Grab { input, base } => return grab_file(root, &input, base.as_ref()).await,
        Command::Links => {
            for (index, url) in Inbox::open(&root.join("links.db"))
                .await?
                .list()
                .await?
                .iter()
                .enumerate()
            {
                println!("{} {url}", index + 1);
            }
            return Ok(());
        }
        Command::Package {
            name,
            folder,
            priority,
        } => {
            let folder = directory(&folder)?;
            if folder.starts_with(root) {
                return Err(Error::Path);
            }
            Packages::open(&root.join("packages.db"))
                .await?
                .add(&Package {
                    name,
                    folder,
                    priority,
                })
                .await?;
            return Ok(());
        }
        Command::Packages => {
            for p in Packages::open(&root.join("packages.db"))
                .await?
                .list()
                .await?
            {
                println!("{} {} {}", p.priority, p.name, p.folder.display());
            }
            return Ok(());
        }
        _ => (),
    }
    dispatch(root, command).await
}

async fn dispatch(root: &Path, command: Command) -> Result {
    let catalog = Catalog::open(&root.join("catalog.db")).await?;
    let monitor = Monitor::open(root)?;
    let mut jobs = catalog.list().await?;
    for job in &mut jobs {
        let dir = directory(&root.join(job.id.0.to_string()))?;
        let previous = job.state;
        recover(&catalog, job, &dir).await?;
        if previous != job.state {
            snapshot(&monitor, job.id, job.state, &job.output);
        }
    }
    match command {
        Command::Add {
            source,
            output,
            digest,
            package,
        } => {
            let job = enqueue(root, &catalog, source, output, digest, package).await?;
            snapshot(&monitor, job.id, job.state, &job.output);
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
            connections,
        } => {
            let bindings = Packages::open(&root.join("packages.db"))
                .await?
                .assignments()
                .await?;
            let runtime = transfer::Runtime {
                limits: Limits::open(root)?,
                monitor,
                connections,
            };
            start(root, &catalog, jobs, limit, per_host, &runtime, &bindings).await?;
        }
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
            snapshot(&monitor, job.id, to, &job.output);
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
    runtime: &transfer::Runtime,
    bindings: &HashMap<JobId, Package>,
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
    let results = parallel::run_prioritized(
        tasks,
        limit,
        per_host,
        |id| bindings.get(&id).map_or(0, |p| p.priority),
        |job, token| {
            let dir = root.join(job.id.0.to_string());
            let result = runtime.execute(&job, &dir, &token);
            let state = if result.is_ok() {
                State::Completed
            } else {
                requested(&dir).ok().flatten().unwrap_or(State::Failed)
            };
            snapshot(&runtime.monitor, job.id, state, &job.output);
            result
        },
    )?;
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

fn snapshot(monitor: &Monitor, id: JobId, state: State, output: &Path) {
    let total = (state == State::Completed)
        .then(|| output.metadata().ok().map(|m| m.len()))
        .flatten();
    if let Err(e) = monitor.update(id, state, total.unwrap_or_default(), total) {
        eprintln!("job {}: snapshot failed: {e}", id.0);
    }
}

fn fetch_page(url: &Url) -> Result<String> {
    let response =
        jd_download::session::Session::new()?.get(url.as_str(), &http::HeaderMap::new())?;
    if response.status() != http::StatusCode::OK {
        return Err(Error::Status(response.status()));
    }
    if !response
        .headers()
        .get(http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| {
            v.split(';')
                .next()
                .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("text/html"))
        })
    {
        return Err(io::Error::other("expected a Bunkr HTML page").into());
    }
    let mut text = String::new();
    response
        .into_body()
        .take((1 << 20) + 1)
        .read_to_string(&mut text)?;
    Ok(text)
}

fn page_links(url: &Url, text: &str) -> Result<Vec<Url>> {
    if grab::is_file_page(url) {
        Ok(vec![grab::bunkr_media(text, url)?])
    } else {
        Ok(grab::album(text, url)?)
    }
}

pub fn resolve_page(url: Url) -> Result<Url> {
    if grab::is_album(&url) {
        return Err(io::Error::other("album page: use grab ALBUM_URL").into());
    }
    if grab::is_file_page(&url) {
        return Ok(grab::bunkr_media(&fetch_page(&url)?, &url)?);
    }
    Ok(url)
}

async fn grab_file(root: &Path, input: &Path, base: Option<&Url>) -> Result {
    let source: Box<dyn Read> = if input == Path::new("-") {
        Box::new(io::stdin())
    } else {
        Box::new(File::open(input)?)
    };
    let mut text = String::new();
    source.take((1 << 20) + 1).read_to_string(&mut text)?;
    let urls = match base {
        Some(url) if grab::is_album(url) || grab::is_file_page(url) => page_links(url, &text)?,
        _ => grab::extract(&text, base)?,
    };
    collect(root, urls).await
}

async fn collect(root: &Path, urls: Vec<Url>) -> Result {
    let registry = commands::registry()?;
    let inbox = Inbox::open(&root.join("links.db")).await?;
    let mut count = 0;
    for url in urls {
        let plan = registry.resolve(&url, &CancelToken::default())?;
        count += usize::from(inbox.insert(&plan.url).await?);
    }
    println!("Collected {count} new links");
    Ok(())
}

async fn enqueue(
    root: &Path,
    catalog: &Catalog,
    source: Source,
    output: Option<PathBuf>,
    digest: Option<Digest>,
    package: Option<String>,
) -> Result<Job> {
    let url = match source {
        Source::Url(url) => url,
        Source::Link(id) => {
            let index = usize::try_from(id - 1).map_err(|_| commands::Error::Id)?;
            let links = Inbox::open(&root.join("links.db")).await?.list().await?;
            links
                .into_iter()
                .nth(index)
                .ok_or_else(|| io::Error::other("unknown link"))?
        }
    };
    let url = resolve_page(url)?;
    let plan = commands::registry()?.resolve(&url, &CancelToken::default())?;
    let mut output = output
        .or_else(|| plan.filename.map(PathBuf::from))
        .ok_or(commands::Error::Filename)?;
    let url = plan.url;
    let binding = if let Some(name) = package {
        if output.file_name() != Some(output.as_os_str()) {
            return Err(Error::Path);
        }
        let packages = Packages::open(&root.join("packages.db")).await?;
        let package = packages
            .list()
            .await?
            .into_iter()
            .find(|p| p.name == name)
            .ok_or(jd_download::packages::Error::Missing)?;
        output = package.folder.join(output);
        Some((packages, name))
    } else {
        None
    };
    let slot = reserve(&output)?;
    if slot.path().starts_with(root.canonicalize()?) {
        return Err(Error::Path);
    }
    let job = catalog.add(url.as_str(), slot.path(), digest).await?;
    directory(&root.join(job.id.0.to_string()))?;
    if let Some((packages, name)) = binding
        && let Err(error) = packages.bind(job.id, &name).await
    {
        catalog
            .transition(job.id, job.state, State::Cancelled)
            .await?;
        return Err(error.into());
    }
    Ok(job)
}
