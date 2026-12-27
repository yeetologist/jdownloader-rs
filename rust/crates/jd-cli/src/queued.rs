pub(crate) mod providers;
use crate::{
    Error,
    activation::Live,
    collection,
    commands::{self, Args, Command, Source},
    reserve, transfer,
};
use jd_download::{
    bulk,
    catalog::{Catalog, Job, State},
    checkpoint::JobId,
    direct::Inbox,
    grab,
    integrity::Digest,
    live_queue::GlobalControl,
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
    env,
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
    match &args.command {
        Command::Extract {
            source,
            dest,
            options,
        } => {
            report_extraction(&jd_download::archive::extract_with(source, dest, options)?);
            return Ok(());
        }
        Command::Temporary(path) => return crate::temporary(path),
        Command::Rules(rule_args) => {
            let root = directory(&args.root)?;
            return crate::automation::run(&root, rule_args);
        }
        Command::Collection(collection_args) => {
            let root = directory(&args.root)?;
            return crate::collection_cli::run(&root, collection_args.clone()).await;
        }
        Command::MediaItems(items_args) => {
            let root = directory(&args.root)?;
            return crate::grabber::media_items(&root, items_args).await;
        }
        _ => (),
    }
    let root = directory(&args.root)?;
    match &args.command {
        Command::Daemon => return crate::daemon::run(&root, false).await,
        Command::DaemonAuto => return crate::daemon::run(&root, true).await,
        Command::DaemonStatus => crate::daemon::status(&root, false)?,
        Command::DaemonStop => crate::daemon::status(&root, true)?,
        Command::Serve { port, start } => return serve(&root, *port, *start).await,
        Command::Status => print!("{}", monitor::status(&root)?),
        Command::Events => print!("{}", monitor::events(&root)?),
        Command::Logs(job) => crate::diagnostics::print(&root, *job)?,
        Command::Limit { job, rate } => throttle::set(&root, job.map(JobId), *rate)?,
        Command::Schedule(sub) => return crate::schedule_watch_cli::run_schedule(&root, sub).await,
        Command::Watch(sub) => return crate::schedule_watch_cli::run_watch(&root, sub).await,
        Command::Extraction(sub) => return crate::extraction::execute(&root, sub),
        Command::Profile(sub) => return crate::insights::profile_cmd(&root, sub),
        Command::Disk(sub) => return crate::insights::disk_cmd(&root, sub).await,
        Command::Troubleshoot(sub) => return crate::insights::troubleshoot_cmd(&root, sub).await,
        Command::Attention(sub) => return crate::attention::run(&root, sub).await,
        Command::HistoryQuery(sub) => return crate::insights::history_cmd(&root, sub).await,
        _ => return locked(&root, args.command).await,
    }
    Ok(())
}

async fn serve(root: &Path, port: u16, start: bool) -> Result {
    use jd_download::local;
    let token = CancelToken::default();
    if !start {
        return Ok(local::serve(root, port, &token)?);
    }
    let listener = local::bind(port)?;
    let command = commands::start(&mut std::iter::empty())?;
    let stop = token.clone();
    let path = root.to_owned();
    let server =
        std::thread::Builder::new().spawn(move || local::serve_bound(&path, &listener, &stop))?;
    let result = locked(root, command).await;
    token.cancel();
    server
        .join()
        .map_err(|_| io::Error::other("server stopped"))??;
    result
}

async fn links(root: &Path) -> Result<Vec<Url>> {
    Ok(Inbox::open(&root.join("links.db")).await?.list().await?)
}

fn link(urls: &[Url], id: u64) -> Result<&Url> {
    let index = usize::try_from(id.checked_sub(1).ok_or(commands::Error::Id)?)
        .map_err(|_| commands::Error::Id)?;
    urls.get(index)
        .ok_or_else(|| io::Error::other("unknown link").into())
}

pub(crate) async fn locked(root: &Path, command: Command) -> Result {
    locked_with(root, command, None).await
}

fn exclusive(command: &Command) -> bool {
    matches!(
        command,
        Command::Start { .. } | Command::Mirror(_) | Command::Serve { .. } | Command::Forget(_)
    )
}

fn shared(command: &Command) -> bool {
    matches!(
        command,
        Command::RemotePage(_)
            | Command::Grab { .. }
            | Command::Links(_)
            | Command::LinksJson
            | Command::Filtered
            | Command::RestoreFiltered(_)
            | Command::ClearFiltered
            | Command::RemoveLinks(_)
            | Command::Check(_)
            | Command::Package { .. }
            | Command::Packages
            | Command::Edit { .. }
            | Command::RemovePackage(_)
            | Command::Unbind(_)
    )
}

pub(crate) async fn locked_with(root: &Path, command: Command, global: Control) -> Result {
    if shared(&command) {
        return inbox(root, command).await;
    }
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("queue.lock"))?;
    let held = match lock.try_lock() {
        Ok(()) => true,
        Err(TryLockError::Error(e)) => return Err(e.into()),
        Err(TryLockError::WouldBlock) if exclusive(&command) => return Err(Error::QueueBusy),
        Err(TryLockError::WouldBlock) => false,
    };
    if let Command::Mirror(raw) = command {
        let cmd = crate::mirrors::parse(&mut raw.into_iter())?;
        return crate::mirrors::execute(root, cmd).await;
    }
    dispatch(root, command, global, held).await
}

async fn remote_cloud_page(root: &Path, url: &Url) -> Option<Result> {
    if jd_download::googledrive::is_folder(url) {
        let mut batch = crate::grabber::Batch::default();
        return Some(match googledrive_items(url, &mut batch) {
            Ok((items, partial)) => match collect(root, items, &mut batch).await {
                Ok(()) => partial.map_or(Ok(()), Err),
                Err(e) => Err(e),
            },
            Err(e) => Err(e),
        });
    }
    if jd_download::googledrive::is_file(url) {
        let canon = jd_download::googledrive::canonical(url).unwrap_or_else(|| url.clone());
        return Some(
            collect(
                root,
                vec![canon.into()],
                &mut crate::grabber::Batch::default(),
            )
            .await,
        );
    }
    if jd_download::mediafire::is_folder(url) {
        let mut batch = crate::grabber::Batch::default();
        return Some(match mediafire_items(url, &mut batch) {
            Ok((items, partial)) => match collect(root, items, &mut batch).await {
                Ok(()) => partial.map_or(Ok(()), Err),
                Err(e) => Err(e),
            },
            Err(e) => Err(e),
        });
    }
    if jd_download::mediafire::is_file(url) {
        let canon = jd_download::mediafire::canonical(url).unwrap_or_else(|| url.clone());
        return Some(
            collect(
                root,
                vec![canon.into()],
                &mut crate::grabber::Batch::default(),
            )
            .await,
        );
    }
    None
}

async fn remote_page(root: &Path, url: Url) -> Result {
    let batch = &mut crate::grabber::Batch::default();
    if jd_download::gofile::is_share(&url) {
        return collect(root, shared_folder(&url, batch)?, batch).await;
    }
    if jd_download::pixeldrain::is_expandable(&url) {
        return collect(
            root,
            pixeldrain_items(&url, jd_download::pixeldrain::Selection::Selected)?,
            batch,
        )
        .await;
    }
    if jd_download::pixeldrain::is_entry(&url) {
        let canon = jd_download::pixeldrain::canonical(&url).unwrap_or(url);
        return collect(root, vec![canon.into()], batch).await;
    }
    if jd_download::cyberfile::is_collection(&url) {
        let (entries, partial) = cyberfile_items(&url)?;
        remember_cyberfile(root, &entries).await?;
        collect(
            root,
            entries.into_iter().map(Collected::from).collect(),
            batch,
        )
        .await?;
        return partial.map_or(Ok(()), Err);
    }
    if jd_download::cyberfile::is_file(&url) {
        let canon = jd_download::cyberfile::canonical(&url).unwrap_or(url);
        return collect(root, vec![canon.into()], batch).await;
    }
    if jd_download::xfs::is_folder(&url) {
        let (items, partial) = xfs_items(&url, batch)?;
        collect(root, items, batch).await?;
        return partial.map_or(Ok(()), Err);
    }
    if let Some(canon) = canonical_video(&url) {
        return collect(root, vec![canon.into()], batch).await;
    }
    if let Some(res) = remote_api_page(root, &url).await {
        return res;
    }
    if jd_download::filester::is_folder(&url) {
        return collect(root, filester_items(&url)?, batch).await;
    }
    if jd_download::filester::is_file(&url) {
        let canon = jd_download::filester::canonical(&url).unwrap_or(url);
        return collect(root, vec![canon.into()], batch).await;
    }
    if let Some(res) = remote_cloud_page(root, &url).await {
        return res;
    }
    if let Some(canon) = jd_download::rapidgator::canonical(&url)
        .or_else(|| jd_download::templates::canonical(&url))
        .or_else(|| jd_download::hosts::canonical(&url))
    {
        return collect(root, vec![canon.into()], batch).await;
    }
    if jd_download::decrypters::is_container(&url) {
        let (items, partial) = decrypter_items(&url, batch)?;
        collect(root, items, batch).await?;
        return partial.map_or(Ok(()), Err);
    }
    if grab::is_file_page(&url) {
        return collect(root, vec![resolve_page(url)?.stored.into()], batch).await;
    }
    collect(root, plain(album_links(&url)?), batch).await
}

async fn inbox(root: &Path, command: Command) -> Result {
    match command {
        Command::RemotePage(url) => remote_page(root, url).await,
        Command::Grab {
            input,
            base,
            expand,
            selected,
            json,
        } => grab_file(root, &input, base.as_ref(), (expand, selected, json)).await,
        Command::LinksJson => crate::grabber::links_json(root).await,
        Command::Links(selection) => {
            let urls = links(root).await?;
            let ids = match selection {
                Some(spec) => bulk::select(&urls, &spec)?,
                None => (1..=u64::try_from(urls.len()).map_err(|_| Error::Usage)?).collect(),
            };
            for id in ids {
                println!("{id} {}", link(&urls, id)?);
            }
            Ok(())
        }
        command @ (Command::Filtered | Command::RestoreFiltered(_) | Command::ClearFiltered) => {
            filtered(root, command).await
        }
        Command::RemoveLinks(spec) => {
            let inbox = Inbox::open(&root.join("links.db")).await?;
            let urls = inbox.list().await?;
            let ids = bulk::select(&urls, &spec)?;
            bulk::remove(&inbox, &ids).await?;
            forget_meta(root, &urls, &ids).await?;
            println!("Removed {} links", ids.len());
            Ok(())
        }
        Command::Check(id) => {
            let urls = links(root).await?;
            let stored = link(&urls, id)?.clone();
            if providers::supported(&stored) || jd_download::providers::unsupported_page(&stored) {
                return providers::check(root, &stored, id).await;
            }
            let url = if jd_download::cyberfile::is_file(&stored) {
                Resolved {
                    stored: stored.clone(),
                    dynamic: None,
                    filename: None,
                    digest: None,
                }
            } else {
                resolve_page(stored.clone())?
            };
            let info = match url.dynamic {
                Some(file) => jd_download::metadata::check_bunkr(&file)?,
                None => jd_download::metadata::check(&url.stored)?,
            };
            let extra = collection::file_pass(root, &stored, &info).await?;
            println!("{id} {info}");
            for line in extra {
                println!("{id} {line}");
            }
            Ok(())
        }
        command => packages(root, command).await,
    }
}

async fn packages(root: &Path, command: Command) -> Result {
    let store = Packages::open(&root.join("packages.db")).await?;
    match command {
        Command::Edit {
            name,
            rename,
            folder,
            priority,
        } => {
            let mut p = store
                .list()
                .await?
                .into_iter()
                .find(|p| p.name == name)
                .ok_or(jd_download::packages::Error::Missing)?;
            if let Some(folder) = folder {
                p.folder = directory(&folder)?;
                if p.folder.starts_with(root) {
                    return Err(Error::Path);
                }
            }
            if let Some(rename) = rename {
                p.name = rename;
            }
            if let Some(priority) = priority {
                p.priority = priority;
            }
            store.edit(&name, &p).await?;
        }
        Command::RemovePackage(name) => store.remove(&name).await?,
        Command::Unbind(id) => store.unbind(JobId(id)).await?,
        Command::Package {
            name,
            folder,
            priority,
        } => {
            let folder = directory(&folder)?;
            if folder.starts_with(root) {
                return Err(Error::Path);
            }
            store
                .add(&Package {
                    name,
                    folder,
                    priority,
                })
                .await?;
        }
        Command::Packages => {
            for p in store.list().await? {
                println!("{} {} {}", p.priority, p.name, p.folder.display());
            }
        }
        _ => return Err(Error::Usage),
    }
    Ok(())
}

async fn recover_jobs(root: &Path, catalog: &Catalog, monitor: &Monitor) -> Result<Vec<Job>> {
    let mut jobs = catalog.list().await?;
    for job in &mut jobs {
        let dir = directory(&root.join(job.id.0.to_string()))?;
        let previous = job.state;
        recover(catalog, job, &dir).await?;
        if previous == State::Running && job.state != State::Running {
            crate::diagnostics::outcome(root, job.id, job.state, None);
        }
        if previous != job.state {
            snapshot(monitor, job.id, job.state, &job.output);
        }
    }
    Ok(jobs)
}

async fn dispatch(root: &Path, command: Command, global: Control, held: bool) -> Result {
    let catalog = Catalog::open(&root.join("catalog.db")).await?;
    match command {
        Command::History => return crate::history::list(&catalog).await,
        Command::Forget(id) => return crate::history::forget(root, &catalog, JobId(id)).await,
        _ => (),
    }
    if !held {
        return alongside(root, &catalog, command).await;
    }
    let monitor = Monitor::open(root)?;
    let jobs = recover_jobs(root, &catalog, &monitor).await?;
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
        Command::Promote { selection, package } => {
            let urls = links(root).await?;
            let ids = promotable(root, &urls, bulk::select(&urls, &selection)?)?;
            let mut first_failure = None;
            for id in ids {
                let source = Source::Link(id);
                match enqueue(root, &catalog, source, None, None, package.clone()).await {
                    Ok(job) => {
                        snapshot(&monitor, job.id, job.state, &job.output);
                        println!("{} Queued {}", job.id.0, job.output.display());
                    }
                    Err(error) => {
                        first_failure.get_or_insert_with(|| error.desktop_code());
                        eprintln!("link {id}: {error}");
                    }
                }
            }
            if let Some(code) = first_failure {
                return Err(Error::Promotion(code));
            }
        }
        Command::List => {
            for job in jobs {
                println!("{} {:?} {}", job.id.0, job.state, job.output.display());
            }
        }
        command @ Command::Start { .. } => {
            begin(root, &catalog, jobs, monitor, command, global).await?;
        }
        Command::Retry(id) => {
            let job = jobs
                .iter()
                .find(|j| j.id.0 == id)
                .ok_or_else(|| io::Error::other("unknown job"))?;
            crate::attention::request_retry_if_present(root, id);
            retry_job(root, &catalog, Some(&monitor), job).await?;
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
            if to == State::Queued && job.state == State::Queued {
                match crate::engine::retry_now(root, job.id)? {
                    jd_download::waits::ClearJobResult::Cleared => {
                        println!("{id} Queued");
                        return Ok(());
                    }
                    jd_download::waits::ClearJobResult::PreservedServerDeadline(until) => {
                        let rem = until
                            .saturating_sub(jd_download::waits::now_ms())
                            .div_ceil(1000);
                        println!("{id} Waiting server-deadline {rem}s");
                        return Ok(());
                    }
                    jd_download::waits::ClearJobResult::None => (),
                }
            }
            catalog.transition(job.id, job.state, to).await?;
            if to == State::Queued {
                crate::attention::request_retry_if_present(root, id);
            } else if to == State::Cancelled {
                crate::attention::cancel_if_present(root, id);
            }
            cleanup(&root.join(id.to_string()), to)?;
            snapshot(&monitor, job.id, to, &job.output);
            println!("{id} {to:?}");
        }
    }
    Ok(())
}

async fn alongside(root: &Path, catalog: &Catalog, command: Command) -> Result {
    match command {
        Command::Add {
            source,
            output,
            digest,
            package,
        } => {
            let job = enqueue(root, catalog, source, output, digest, package).await?;
            println!("{} Queued {}", job.id.0, job.output.display());
        }
        Command::Promote { selection, package } => {
            let urls = links(root).await?;
            let ids = promotable(root, &urls, bulk::select(&urls, &selection)?)?;
            let mut first_failure = None;
            for id in ids {
                match enqueue(root, catalog, Source::Link(id), None, None, package.clone()).await {
                    Ok(job) => println!("{} Queued {}", job.id.0, job.output.display()),
                    Err(error) => {
                        first_failure.get_or_insert_with(|| error.desktop_code());
                        eprintln!("link {id}: {error}");
                    }
                }
            }
            if let Some(code) = first_failure {
                return Err(Error::Promotion(code));
            }
        }
        Command::List => {
            for job in catalog.list().await? {
                println!("{} {:?} {}", job.id.0, job.state, job.output.display());
            }
        }
        command => return control_alongside(root, catalog, &command).await,
    }
    Ok(())
}

async fn retry_job(root: &Path, catalog: &Catalog, monitor: Option<&Monitor>, job: &Job) -> Result {
    match job.state {
        State::Failed => {
            let _ = crate::engine::retry_now(root, job.id)?;
            catalog
                .transition(job.id, State::Failed, State::Queued)
                .await?;
            cleanup(&root.join(job.id.0.to_string()), State::Queued)?;
            if let Some(m) = monitor {
                snapshot(m, job.id, State::Queued, &job.output);
            }
            println!("{} Queued", job.id.0);
            Ok(())
        }
        State::Queued => match crate::engine::retry_now(root, job.id)? {
            jd_download::waits::ClearJobResult::Cleared
            | jd_download::waits::ClearJobResult::None => {
                println!("{} Queued", job.id.0);
                Ok(())
            }
            jd_download::waits::ClearJobResult::PreservedServerDeadline(until) => {
                let rem = until
                    .saturating_sub(jd_download::waits::now_ms())
                    .div_ceil(1000);
                println!("{} Waiting server-deadline {rem}s", job.id.0);
                Ok(())
            }
        },
        State::Paused => Err(io::Error::other("job is paused; use resume").into()),
        State::Running => Err(Error::QueueBusy),
        _ => Err(io::Error::other("job is not retryable").into()),
    }
}

async fn control_alongside(root: &Path, catalog: &Catalog, command: &Command) -> Result {
    if let Command::Retry(id) = *command {
        let job = catalog
            .list()
            .await?
            .into_iter()
            .find(|j| j.id.0 == id)
            .ok_or_else(|| io::Error::other("unknown job"))?;
        return retry_job(root, catalog, None, &job).await;
    }
    let (id, to) = match *command {
        Command::Pause(id) => (id, State::Paused),
        Command::Cancel(id) => (id, State::Cancelled),
        Command::Resume(id) => (id, State::Queued),
        _ => return Err(Error::QueueBusy),
    };
    let job = catalog
        .list()
        .await?
        .into_iter()
        .find(|j| j.id.0 == id)
        .ok_or_else(|| io::Error::other("unknown job"))?;
    if to == State::Queued && job.state == State::Queued {
        match crate::engine::retry_now(root, job.id)? {
            jd_download::waits::ClearJobResult::Cleared => {
                println!("{id} Queued");
                return Ok(());
            }
            jd_download::waits::ClearJobResult::PreservedServerDeadline(until) => {
                let rem = until
                    .saturating_sub(jd_download::waits::now_ms())
                    .div_ceil(1000);
                println!("{id} Waiting server-deadline {rem}s");
                return Ok(());
            }
            jd_download::waits::ClearJobResult::None => (),
        }
    }
    let Some((id, signal)) = control(command) else {
        if job.state == State::Running {
            return Err(Error::QueueBusy);
        }
        catalog.transition(job.id, job.state, to).await?;
        signals::clear(&root.join(id.to_string()))?;
        println!("{id} {to:?}");
        return Ok(());
    };
    signals::send(&root.join(id.to_string()), signal)?;
    if job.state != State::Running && catalog.transition(job.id, job.state, to).await.is_ok() {
        cleanup(&root.join(id.to_string()), to)?;
    }
    println!("{id} {signal:?} requested");
    Ok(())
}

async fn begin(
    root: &Path,
    catalog: &Catalog,
    jobs: Vec<Job>,
    monitor: Monitor,
    command: Command,
    global: Control,
) -> Result {
    let Command::Start {
        jobs: limit,
        per_host,
        connections,
        extract,
        defer,
        timeouts,
        retry,
    } = command
    else {
        return Err(Error::Usage);
    };
    let has_mirrors = root.join("mirrors.db").exists();
    if !has_mirrors && !jobs.iter().any(|job| job.state == State::Queued) {
        return Ok(());
    }
    let (limit, per_host, connections) =
        crate::insights::apply_active_profile_limits(root, limit, per_host, connections);
    let plan = Plan::load(root, catalog, limit, global).await?;
    let runtime = transfer::Runtime {
        limits: Limits::open(root)?,
        monitor,
        connections,
        extract,
        timeouts,
        retry,
        defer,
        hints: crate::engine::Hints::default(),
    };
    let mirrored = if root.join("mirrors.db").exists() {
        crate::mirrors::run_groups(root, &runtime).await
    } else {
        Ok(())
    };
    let outcome = if jobs.iter().any(|job| job.state == State::Queued) {
        start(root, catalog, jobs, limit, per_host, &runtime, &plan)
    } else {
        Ok(())
    };
    plan.settle(catalog).await?;
    plan.automate(root, catalog).await?;
    mirrored?;
    outcome?;
    Ok(())
}

fn requested(dir: &Path) -> io::Result<Option<State>> {
    Ok(signals::pending(dir)?.map(|s| match s {
        Signal::Pause => State::Paused,
        Signal::Cancel => State::Cancelled,
    }))
}

fn cleanup(dir: &Path, state: State) -> io::Result<()> {
    if matches!(state, State::Completed | State::Cancelled) {
        jd_download::segments::cleanup(dir)?;
        if let (Some(root), Some(id)) = (dir.parent(), dir.file_name().and_then(|n| n.to_str())) {
            let staging = root.join("media-staging").join(format!("media-job-{id}"));
            if staging.exists() {
                let _ = fs::remove_dir_all(staging);
            }
        }
    }
    Ok(())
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
    cleanup(dir, to)?;
    if signal.is_some() {
        signals::clear(dir)?;
    }
    Ok(())
}

struct Hosts(std::sync::Mutex<HashMap<String, HostKey>>);

impl Hosts {
    fn tasks(&self, jobs: Vec<Job>) -> Result<Vec<Task<Job>>> {
        let mut hosts = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut tasks = Vec::new();
        for job in jobs.into_iter().filter(|j| j.state == State::Queued) {
            let url = Url::parse(&job.url).map_err(|_| Error::Url)?;
            let name = jd_download::providers::scheduling_host(&url)
                .ok_or(Error::Url)?
                .to_owned();
            let key = HostKey(hosts.len() as u64);
            let host = *hosts.entry(name).or_insert(key);
            tasks.push(Task {
                job: job.id,
                host,
                value: job,
            });
        }
        Ok(tasks)
    }
}

const REFILL: std::time::Duration = std::time::Duration::from_millis(500);

fn refill(
    catalog: &Catalog,
    plan: &Plan,
    hosts: &Hosts,
    known: &dyn Fn(JobId) -> bool,
) -> Vec<Task<Job>> {
    let Ok(Ok(jobs)) = blocking(catalog.list()) else {
        return Vec::new();
    };
    let skipped = plan.skipped();
    let fresh: Vec<Job> = jobs
        .into_iter()
        .filter(|job| job.state == State::Queued && !known(job.id) && !skipped.contains(&job.id))
        .collect();
    if fresh.is_empty() || blocking(plan.refresh(catalog)).is_err() {
        return Vec::new();
    }
    hosts.tasks(fresh).unwrap_or_default()
}

const HARD_CONNECTIONS: usize = 256;

fn forced_extra(max_forced: u16, limit: usize, connections: usize) -> usize {
    let ceiling = HARD_CONNECTIONS / connections.max(1);
    usize::from(max_forced).min(ceiling.saturating_sub(limit))
}

fn wants_extraction(root: &Path) -> bool {
    std::thread::scope(|scope| {
        scope
            .spawn(|| blocking(collection::extraction_prefs(root)))
            .join()
    })
    .ok()
    .and_then(std::result::Result::ok)
    .is_some_and(|preferred| preferred.values().any(|extract| *extract))
}
fn start(
    root: &Path,
    catalog: &Catalog,
    jobs: Vec<Job>,
    limit: usize,
    per_host: usize,
    runtime: &transfer::Runtime,
    plan: &Plan,
) -> Result {
    let mut jobs = jobs;
    plan.live.arrange(&mut jobs);
    let hosts = Hosts(std::sync::Mutex::default());
    let tasks = hosts.tasks(jobs)?;
    let feed = parallel::Feed {
        global: limit,
        per_host,
        tick: REFILL,
        linger: std::time::Duration::ZERO,
    };
    let is_forced = |id| plan.live.is_forced(id);
    let policies = jd_download::insights::profiles::ProfileStore::load(root).ok();
    let forced = parallel::Forced {
        cap: &|job| providers::cap(job, policies.as_ref(), limit, per_host),
        extra: forced_extra(
            crate::existing::policy(root)?.max_forced,
            limit,
            runtime.connections,
        ),
        is_forced: &is_forced,
    };
    let feed = parallel::Feed {
        per_host: if per_host >= limit {
            per_host.saturating_add(forced.extra)
        } else {
            per_host
        },
        ..feed
    };
    let wanted = wants_extraction(root);
    let done = std::sync::atomic::AtomicBool::new(false);
    let (results, extracted) = std::thread::scope(|scope| {
        scope.spawn(|| drain_while_running(root, catalog, plan, &done));
        let extractor = (runtime.extract || wanted)
            .then(|| scope.spawn(|| crate::extraction::worker(root, &done)));
        let runner = scope.spawn(|| {
            parallel::run_forced(
                tasks,
                &feed,
                &forced,
                |id| plan.live.priority(id, &plan.bindings()),
                |known| refill(catalog, plan, &hosts, known),
                |job, token| activate(root, catalog, runtime, plan, &job, &token),
            )
        });
        let results = runner
            .join()
            .unwrap_or(Err(parallel::Error::WorkerPanicked));
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        let extracted = extractor.map(|worker| {
            worker
                .join()
                .unwrap_or(Err(Error::Parallel(parallel::Error::WorkerPanicked)))
        });
        (results, extracted)
    });
    let failed = report_finished(results?)?;
    let extraction_failed = match extracted {
        Some(Ok(summary)) => {
            crate::extraction::report(root, &summary);
            summary.failed()
        }
        Some(Err(error)) => {
            eprintln!("extraction: {error}");
            true
        }
        None => false,
    };
    if failed || extraction_failed {
        return Err(Error::Failed);
    }
    Ok(())
}

fn report_finished(results: Vec<(JobId, Finished)>) -> Result<bool> {
    let mut failed = false;
    for (id, finished) in results {
        let (state, outcome) = match finished {
            Finished::Skipped => continue,
            Finished::Waiting(wait) => {
                println!("{}", crate::engine::line(id, &wait));
                continue;
            }
            Finished::Conflict(conflict) => {
                println!("{}", crate::existing::line(&conflict));
                continue;
            }
            Finished::Attention(item) => {
                println!(
                    "{} Attention {} {}",
                    id.0,
                    item.detection.code(),
                    item.reason
                );
                continue;
            }
            Finished::Done(state, outcome) => (state, outcome),
            Finished::Catalog(error) => return Err(error),
        };
        if let Err(e) = &outcome
            && state == State::Failed
        {
            failed = true;
            eprintln!("job {}: {e}", id.0);
        }
        println!("{} {state:?}", id.0);
    }
    Ok(failed)
}

enum Finished {
    Skipped,
    Attention(Box<jd_download::attention::AttentionItem>),
    Conflict(jd_download::conflicts::Conflict),
    Waiting(jd_download::waits::Wait),
    Done(State, Result<PathBuf>),
    Catalog(Error),
}

fn blocking<T>(work: impl std::future::Future<Output = T>) -> io::Result<T> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()?
        .block_on(work))
}

pub(crate) type Control = Option<std::sync::Arc<std::sync::Mutex<GlobalControl>>>;

type Media = HashMap<JobId, jd_download::catalog::MediaJobRecord>;

pub(crate) struct Plan {
    bindings: std::sync::Mutex<HashMap<JobId, Package>>,
    packages: Packages,
    live: Live,
    media: std::sync::Mutex<Media>,
    gates: std::sync::Arc<crate::media::MediaExecutionGates>,
    slots: usize,
    ran: std::sync::Mutex<Vec<(Job, State)>>,
    skipped: std::sync::Mutex<std::collections::HashSet<JobId>>,
}

impl Plan {
    fn bindings(&self) -> HashMap<JobId, Package> {
        self.bindings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn media(&self, job: JobId) -> Option<jd_download::catalog::MediaJobRecord> {
        self.media
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&job)
            .cloned()
    }

    fn skipped(&self) -> std::collections::HashSet<JobId> {
        self.skipped
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn skip(&self, job: JobId) {
        self.skipped
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(job);
    }

    async fn refresh(&self, catalog: &Catalog) -> Result {
        let bindings = self.packages.assignments().await?;
        let media: Media = catalog
            .list_media()
            .await?
            .into_iter()
            .map(|r| (r.job, r))
            .collect();
        *self
            .bindings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = bindings;
        *self
            .media
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = media;
        Ok(())
    }

    async fn automate(&self, root: &Path, catalog: &Catalog) -> Result {
        let ran = std::mem::take(
            &mut *self
                .ran
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        let jobs: Vec<Job> = ran.iter().map(|(job, _)| job.clone()).collect();
        let outcomes: Vec<(JobId, State)> =
            ran.iter().map(|(job, state)| (job.id, *state)).collect();
        let bindings = self.bindings();
        crate::automation::dispatch_queue_batch(root, catalog, &jobs, &bindings, &outcomes).await
    }

    async fn settle(&self, catalog: &Catalog) -> Result {
        self.live.finish(&self.live.attempted()).await?;
        let jobs = catalog.list().await?;
        self.live.settle(&jobs, &self.bindings()).await
    }

    async fn load(root: &Path, catalog: &Catalog, slots: usize, control: Control) -> Result<Self> {
        let packages = Packages::open(&root.join("packages.db")).await?;
        let bindings = packages.assignments().await?;
        let live = Live::load(root, control).await?;
        live.drain(root, catalog, &packages, slots).await?;
        if live.is_set() && live.mark_reached(&catalog.list().await?, &bindings) {
            live.clear_mark().await?;
        }
        Ok(Self {
            bindings: std::sync::Mutex::new(bindings),
            packages,
            live,
            media: std::sync::Mutex::new(
                catalog
                    .list_media()
                    .await?
                    .into_iter()
                    .map(|r| (r.job, r))
                    .collect(),
            ),
            gates: std::sync::Arc::default(),
            slots,
            ran: std::sync::Mutex::default(),
            skipped: std::sync::Mutex::default(),
        })
    }
}

fn activate(
    root: &Path,
    catalog: &Catalog,
    runtime: &transfer::Runtime,
    plan: &Plan,
    job: &Job,
    token: &CancelToken,
) -> Finished {
    let current = || {
        blocking(catalog.list())
            .ok()
            .and_then(std::result::Result::ok)
    };
    if !plan.live.admit(job.id, current, &plan.bindings()) {
        plan.skip(job.id);
        return Finished::Skipped;
    }
    match crate::engine::blocked(root, job.id, &job.url) {
        Ok(Some(wait)) => {
            plan.skip(job.id);
            return Finished::Waiting(wait);
        }
        Ok(None) => (),
        Err(error) => {
            plan.skip(job.id);
            return Finished::Catalog(error);
        }
    }
    match crate::attention::blocking_job(root, job.id.0) {
        Ok(Some(item)) => {
            plan.skip(job.id);
            return Finished::Attention(Box::new(item));
        }
        Ok(None) => (),
        Err(error) => {
            plan.skip(job.id);
            return Finished::Catalog(error);
        }
    }
    let mut job = fresh(catalog, job.id).unwrap_or_else(|| job.clone());
    let dir = root.join(job.id.0.to_string());
    let prepared = if plan.media(job.id).is_some() {
        Ok(crate::existing::Prepared::Proceed(None))
    } else {
        blocking(crate::existing::prepare(
            root, catalog, &mut job, &dir, token,
        ))
        .map_err(Error::from)
        .and_then(|r| r)
    };
    let prepared = match prepared {
        Ok(crate::existing::Prepared::Blocked(conflict)) if runtime.defer => {
            plan.skip(job.id);
            return Finished::Conflict(conflict);
        }
        Ok(prepared) => prepared,
        Err(error) => {
            plan.skip(job.id);
            return Finished::Catalog(error);
        }
    };
    match blocking(catalog.transition(job.id, State::Queued, State::Running)) {
        Ok(Ok(())) => (),
        Ok(Err(_)) => return Finished::Skipped,
        Err(error) => return Finished::Catalog(error.into()),
    }
    if fresh(catalog, job.id).is_some_and(|latest| latest.output != job.output) {
        plan.skip(job.id);
        return match blocking(catalog.transition(job.id, State::Running, State::Queued)) {
            Ok(Ok(())) => Finished::Skipped,
            Ok(Err(error)) => Finished::Catalog(error.into()),
            Err(error) => Finished::Catalog(error.into()),
        };
    }
    let result = run_prepared(root, runtime, plan, &job, &dir, token, prepared);
    conclude(root, catalog, runtime, plan, &job, &dir, result)
}

fn fresh(catalog: &Catalog, id: JobId) -> Option<Job> {
    blocking(catalog.list())
        .ok()
        .and_then(std::result::Result::ok)
        .and_then(|list| list.into_iter().find(|item| item.id == id))
}

fn run_prepared(
    root: &Path,
    runtime: &transfer::Runtime,
    plan: &Plan,
    job: &Job,
    dir: &Path,
    token: &CancelToken,
    prepared: crate::existing::Prepared,
) -> Result<PathBuf> {
    use crate::existing::Prepared;
    let replace = match prepared {
        Prepared::Proceed(replace) => replace,
        Prepared::Reused(path) => return Ok(path),
        Prepared::Skipped(path) => return Err(Error::Skipped(path)),
        Prepared::Blocked(conflict) => return Err(Error::Exists(conflict.path)),
    };
    if let Some(media) = plan.media(job.id) {
        let env = crate::media::MediaRunEnv {
            root,
            dir,
            monitor: &runtime.monitor,
            active_slots: plan.slots,
            gates: &plan.gates,
        };
        return crate::media::execute_media_job(&env, job, &media, token);
    }
    let result = runtime
        .execute_replacing(job, dir, token, replace)
        .map(|()| job.output.clone());
    if let Err(error) = &result
        && let Err(record) = crate::existing::after_failure(root, job, error)
    {
        eprintln!("job {}: {record}", job.id.0);
    }
    result
}

fn conclude(
    root: &Path,
    catalog: &Catalog,
    runtime: &transfer::Runtime,
    plan: &Plan,
    job: &Job,
    dir: &Path,
    result: Result<PathBuf>,
) -> Finished {
    let state = match (&result, requested(dir)) {
        (Ok(_), _) => State::Completed,
        (Err(_), Ok(Some(to))) => to,
        (Err(_), _) => State::Failed,
    };
    let hint = crate::engine::take_hint(&runtime.hints, job.id);
    let deferred = match (&result, state) {
        (Err(error), State::Failed) if runtime.defer => {
            crate::engine::deferral(&job.url, error, hint)
        }
        _ => None,
    };
    let attention_defer = match (&result, state) {
        (Err(error), State::Failed) if runtime.defer && deferred.is_none() => {
            crate::attention::should_defer_attention(error)
        }
        _ => false,
    };
    let state = if deferred.is_some() || attention_defer {
        State::Queued
    } else {
        state
    };
    if let Err(error) = finish(root, catalog, job, state, result.as_ref().err()) {
        return Finished::Catalog(error);
    }
    if state == State::Completed {
        if let Err(error) = crate::existing::clear(root, job.id) {
            return Finished::Catalog(error);
        }
        if let Err(error) = crate::attention::resolve_job(root, job.id.0) {
            return Finished::Catalog(error);
        }
    } else if let Err(error) = &result {
        let server_ms = crate::engine::server_wait(error, hint)
            .and_then(|d| u64::try_from(d.as_millis()).ok())
            .map(|ms| jd_download::waits::now_ms().saturating_add(ms));
        if let Err(att_err) = crate::attention::record_job(root, job, error, server_ms) {
            return Finished::Catalog(att_err);
        }
    }
    let waited = match (deferred, &result) {
        (Some(deferral), Err(error)) => {
            let detail = crate::diagnostics::Failure::classify(error).detail;
            let server = crate::engine::server_wait(error, hint);
            crate::engine::defer_with_server(root, job.id, &job.url, deferral, server, &detail)
                .map(|_| ())
        }
        _ => crate::engine::settle(root, job.id),
    };
    if let Err(error) = waited {
        return Finished::Catalog(error);
    }
    snapshot(
        &runtime.monitor,
        job.id,
        state,
        result.as_ref().map_or(&job.output, |p| p),
    );
    if let Ok(path) = &result
        && blocking(collection::extraction_pref(root, job.id.0))
            .ok()
            .flatten()
            .unwrap_or(runtime.extract)
    {
        let package = plan
            .bindings()
            .get(&job.id)
            .map_or_else(String::new, |package| package.name.clone());
        crate::extraction::completed(root, path, &package, &job.url);
    }
    plan.ran
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push((job.clone(), state));
    Finished::Done(state, result)
}

fn drain_while_running(
    root: &Path,
    catalog: &Catalog,
    plan: &Plan,
    done: &std::sync::atomic::AtomicBool,
) {
    let tick = std::time::Duration::from_millis(250);
    let mut waited = std::time::Duration::ZERO;
    while !done.load(std::sync::atomic::Ordering::Relaxed) {
        std::thread::sleep(tick);
        waited += tick;
        if waited >= std::time::Duration::from_secs(1) {
            waited = std::time::Duration::ZERO;
            if let Err(error) = blocking(plan.live.drain(root, catalog, &plan.packages, plan.slots))
                .map_err(Error::from)
                .and_then(|r| r)
            {
                eprintln!("live queue: {error}");
            }
        }
    }
}

fn finish(
    root: &Path,
    catalog: &Catalog,
    job: &Job,
    state: State,
    error: Option<&Error>,
) -> Result {
    let dir = root.join(job.id.0.to_string());
    blocking(catalog.transition(job.id, State::Running, state))??;
    crate::diagnostics::outcome(root, job.id, state, error);
    crate::insights::record_finished(root, job, state);
    cleanup(&dir, state)?;
    signals::clear(&dir)?;
    Ok(())
}

fn report_extraction(outcome: &jd_download::archive::Outcome) {
    match outcome {
        jd_download::archive::Outcome::Extracted { dest, removed } => {
            println!("Extracted {}", dest.display());
            for path in removed {
                println!("Removed {}", path.display());
            }
        }
        jd_download::archive::Outcome::Skipped(dest) => {
            println!("Skipped existing {}", dest.display());
        }
    }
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
    let response = jd_download::session::Session::new()
        .and_then(|mut session| session.get(url.as_str(), &http::HeaderMap::new()))
        .map_err(Error::PageRequest)?;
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
    page_state(&text)?;
    Ok(text)
}

fn page_state(text: &str) -> Result {
    let lower = text.to_ascii_lowercase();
    if lower.contains("under maintenance") || lower.contains("ongoing server maintenance") {
        return Err(io::Error::other(jd_download::bunkr::Failure::Maintenance).into());
    }
    if lower.contains("down_disabled") {
        return Err(io::Error::other(jd_download::bunkr::Failure::Disabled).into());
    }
    Ok(())
}

fn page_links(url: &Url, text: &str) -> Result<Vec<Url>> {
    if grab::is_file_page(url) {
        Ok(vec![grab::bunkr_media(text, url)?])
    } else {
        Ok(grab::album(text, url)?)
    }
}

fn album_links(url: &Url) -> Result<Vec<Url>> {
    let first = fetch_page(url)?;
    if grab::is_album(url)
        && let Some(advanced) = grab::advanced(url)
    {
        return page_links(url, &fetch_page(&advanced)?);
    }
    page_links(url, &first)
}

pub struct Resolved {
    stored: Url,
    dynamic: Option<jd_download::bunkr::File>,
    filename: Option<String>,
    digest: Option<Digest>,
}

impl Resolved {
    pub fn request(&self) -> Result<Url> {
        match &self.dynamic {
            Some(file) => Ok(file.sign()?),
            None => Ok(self.stored.clone()),
        }
    }
}

fn canonical_video(url: &Url) -> Option<Url> {
    if jd_download::xfs::is_file(url) {
        Some(jd_download::xfs::canonical(url).unwrap_or_else(|| url.clone()))
    } else if jd_download::kvs::is_file(url) {
        Some(jd_download::kvs::canonical(url).unwrap_or_else(|| url.clone()))
    } else if jd_download::streamcash::is_file(url) {
        Some(jd_download::streamcash::canonical(url).unwrap_or_else(|| url.clone()))
    } else {
        None
    }
}

fn direct(stored: Url) -> Resolved {
    Resolved {
        stored,
        dynamic: None,
        filename: None,
        digest: None,
    }
}
fn resolve_host(url: &Url) -> Result<Resolved> {
    if jd_download::googledrive::is_file(url) {
        let file = jd_download::googledrive::File::resolve(url, &CancelToken::default())?;
        return Ok(Resolved {
            stored: jd_download::googledrive::canonical(url).unwrap_or_else(|| url.clone()),
            dynamic: None,
            filename: file.name().map(str::to_owned),
            digest: file.sha256().and_then(|s| s.parse().ok()),
        });
    }
    if jd_download::mediafire::is_file(url) {
        let file = jd_download::mediafire::File::resolve(url, &CancelToken::default())?;
        return Ok(Resolved {
            stored: jd_download::mediafire::canonical(url).unwrap_or_else(|| url.clone()),
            dynamic: None,
            filename: file.name().map(str::to_owned),
            digest: file.sha256().and_then(|s| s.parse().ok()),
        });
    }
    if jd_download::k2s::is_file(url) {
        let file = jd_download::k2s::File::resolve(url, &CancelToken::default())?;
        return Ok(Resolved {
            stored: jd_download::k2s::canonical(url).unwrap_or_else(|| url.clone()),
            dynamic: None,
            filename: Some(file.name().to_owned()),
            digest: None,
        });
    }
    if jd_download::turbobit::is_file(url) {
        let file = jd_download::turbobit::File::resolve(url, &CancelToken::default())?;
        return Ok(Resolved {
            stored: jd_download::turbobit::canonical(url).unwrap_or_else(|| url.clone()),
            dynamic: None,
            filename: Some(file.name().to_owned()),
            digest: None,
        });
    }
    if jd_download::rapidgator::is_file(url) {
        let file = jd_download::rapidgator::File::resolve(url, &CancelToken::default())?;
        return Ok(Resolved {
            stored: jd_download::rapidgator::canonical(url).unwrap_or_else(|| url.clone()),
            dynamic: None,
            filename: file.name().map(str::to_owned),
            digest: None,
        });
    }
    if jd_download::templates::is_file(url) {
        let file = jd_download::templates::File::resolve(url, &CancelToken::default())?;
        return Ok(Resolved {
            stored: jd_download::templates::canonical(url).unwrap_or_else(|| url.clone()),
            dynamic: None,
            filename: Some(file.name().to_owned()),
            digest: None,
        });
    }
    if jd_download::hosts::is_file(url) {
        let file = jd_download::hosts::File::resolve(url, &CancelToken::default())?;
        return Ok(Resolved {
            stored: jd_download::hosts::canonical(url).unwrap_or_else(|| url.clone()),
            dynamic: None,
            filename: file.name().map(str::to_owned),
            digest: None,
        });
    }
    let info = if jd_download::xfs::is_file(url) {
        jd_download::metadata::check_xfs(url)?
    } else if jd_download::kvs::is_file(url) {
        jd_download::metadata::check_kvs(url)?
    } else {
        jd_download::metadata::check_streamcash(url)?
    };
    if !info.available {
        return Err(jd_download::xfs::Error::Missing.into());
    }
    Ok(Resolved {
        stored: canonical_file(url).unwrap_or_else(|| url.clone()),
        filename: info.filename().map(str::to_owned),
        digest: None,
        dynamic: None,
    })
}
fn canonical_file(url: &Url) -> Option<Url> {
    use jd_download::{googledrive, hosts, k2s, mediafire, rapidgator, templates, turbobit};
    googledrive::canonical(url)
        .or_else(|| mediafire::canonical(url))
        .or_else(|| k2s::canonical(url))
        .or_else(|| turbobit::canonical(url))
        .or_else(|| rapidgator::canonical(url))
        .or_else(|| templates::canonical(url))
        .or_else(|| hosts::canonical(url))
        .or_else(|| canonical_video(url))
}
pub fn resolve_page(url: Url) -> Result<Resolved> {
    if jd_download::providers::unsupported_page(&url) {
        return Err(jd_download::xfs::Error::Unsupported.into());
    }
    if providers::supported(&url) {
        return resolve_host(&url);
    }
    jd_download::gofile::is_entry(&url)?;
    if jd_download::pixeldrain::is_expandable(&url) {
        return Err(jd_download::pixeldrain::Error::Page.into());
    }
    if jd_download::pixeldrain::is_entry(&url) {
        let file = jd_download::pixeldrain::File::resolve(&url)?;
        return Ok(Resolved {
            stored: jd_download::pixeldrain::canonical(&url).unwrap_or(url),
            dynamic: None,
            filename: file.name().map(str::to_owned),
            digest: file.sha256().and_then(|s| s.parse().ok()),
        });
    }
    if jd_download::cyberfile::is_collection(&url) {
        return Err(jd_download::cyberfile::Error::Page.into());
    }
    if jd_download::cyberfile::is_file(&url) {
        let file = jd_download::cyberfile::File::resolve(
            &url,
            crate::secrets::book(),
            &CancelToken::default(),
        )?;
        return Ok(Resolved {
            stored: jd_download::cyberfile::canonical(&url).unwrap_or(url),
            dynamic: None,
            filename: file.name().map(str::to_owned),
            digest: None,
        });
    }
    if jd_download::xfs::is_folder(&url) {
        return Err(jd_download::xfs::Error::Page.into());
    }
    if jd_download::k2s::is_folder(&url) {
        return Err(jd_download::k2s::Error::Page.into());
    }

    if jd_download::turbobit::is_folder(&url) {
        return Err(jd_download::turbobit::Error::Page.into());
    }

    if jd_download::filester::is_folder(&url) {
        return Err(jd_download::filester::Error::Page.into());
    }
    if jd_download::filester::is_file(&url) {
        let file = jd_download::filester::File::resolve(&url)?;
        return Ok(Resolved {
            stored: jd_download::filester::canonical(&url).unwrap_or(url),
            dynamic: None,
            filename: file.name().map(str::to_owned),
            digest: file.sha256().and_then(|s| s.parse().ok()),
        });
    }
    if jd_download::googledrive::is_folder(&url) {
        return Err(jd_download::googledrive::Error::Page.into());
    }

    if jd_download::mediafire::is_folder(&url) {
        return Err(jd_download::mediafire::Error::Page.into());
    }

    if jd_download::decrypters::is_container(&url) {
        return Err(io::Error::other("crawler container page: use grab URL").into());
    }
    let url = grab::canonical(&url).unwrap_or(url);
    if grab::is_album(&url) {
        return Err(io::Error::other("album page: use grab ALBUM_URL").into());
    }
    if grab::is_file_page(&url) {
        let html = fetch_page(&url)?;
        return match grab::bunkr_media(&html, &url) {
            Err(grab::Error::NoMedia) => {
                let next = grab::bunkr_intermediate(&html, &url)?;
                let html = fetch_page(&next)?;
                match grab::bunkr_media(&html, &next) {
                    Err(grab::Error::DynamicOnly) => Ok(Resolved {
                        stored: url,
                        dynamic: Some(jd_download::bunkr::File::resolve(&html, &next)?),
                        filename: None,
                        digest: None,
                    }),
                    result => Ok(direct(result?)),
                }
            }
            result => Ok(direct(result?)),
        };
    }
    Ok(direct(url))
}

fn header_name(url: &Url) -> Option<PathBuf> {
    if grab::is_file_page(url)
        || jd_download::gofile::is_entry(url).unwrap_or(true)
        || jd_download::pixeldrain::is_entry(url)
        || jd_download::filester::is_file(url)
        || jd_download::cyberfile::is_supported(url)
        || jd_download::xfs::is_supported(url)
        || jd_download::kvs::is_file(url)
        || jd_download::streamcash::is_file(url)
        || jd_download::googledrive::is_supported(url)
        || jd_download::mediafire::is_supported(url)
        || jd_download::k2s::is_supported(url)
        || jd_download::turbobit::is_supported(url)
        || jd_download::rapidgator::is_file(url)
        || jd_download::templates::is_file(url)
        || jd_download::hosts::is_file(url)
        || jd_download::decrypters::is_container(url)
    {
        return None;
    }
    jd_download::metadata::check(url)
        .ok()
        .and_then(|m| m.filename().map(PathBuf::from))
}

fn stored_page(url: &Url) -> Option<Url> {
    grab::canonical(url).filter(grab::is_file_page)
}

async fn forget_meta(root: &Path, urls: &[Url], ids: &[u64]) -> Result {
    if let Some(store) = jd_download::linkmeta::MetaStore::existing(root).await? {
        let gone: Vec<String> = ids
            .iter()
            .filter_map(|id| link(urls, *id).ok())
            .map(|u| u.as_str().to_owned())
            .collect();
        store.remove(&gone).await?;
    }
    Ok(())
}

fn read_input(input: &Path) -> Result<String> {
    let source: Box<dyn Read> = if input == Path::new("-") {
        Box::new(io::stdin())
    } else {
        Box::new(File::open(input)?)
    };
    let mut text = String::new();
    source.take((1 << 20) + 1).read_to_string(&mut text)?;
    Ok(text)
}

async fn grab_file(
    root: &Path,
    input: &Path,
    base: Option<&Url>,
    (expand, selected, json): (bool, bool, bool),
) -> Result {
    let text = read_input(input)?;
    let mut batch = crate::grabber::Batch::default();
    if let Some(share) = base.filter(|u| jd_download::gofile::is_share(u)) {
        let items = saved_gofile(share, &text, &mut batch)?;
        collect(root, items, &mut batch).await?;
        return if json { batch.emit() } else { Ok(()) };
    }
    let urls = match base {
        Some(url) if grab::is_album(url) || grab::is_file_page(url) => page_links(url, &text)?,
        _ => grab::extract(&text, base)?,
    };
    if !expand {
        batch.media_offline_skipped = crate::grabber::media_candidates(&text).len();
        collect(root, plain(urls), &mut batch).await?;
        return if json { batch.emit() } else { Ok(()) };
    }
    expand_online(root, &text, urls, selected, json, batch).await
}

async fn expand_online(
    root: &Path,
    text: &str,
    urls: Vec<Url>,
    selected: bool,
    json: bool,
    mut batch: crate::grabber::Batch,
) -> Result {
    let selection = if selected {
        jd_download::pixeldrain::Selection::Selected
    } else {
        jd_download::pixeldrain::Selection::All
    };
    let mut crawled = Vec::new();

    let mut partial = None;
    let mut expanded = Vec::new();
    let gathered = crate::unified::gather(urls, |kind, url| {
        let found = match kind {
            crate::unified::Kind::CyberfileCollection => {
                cyberfile_items(url).map(|(entries, failed)| {
                    partial = partial.take().or(failed);
                    let items = entries.iter().cloned().map(Collected::from).collect();
                    crawled.extend(entries);
                    items
                })
            }
            crate::unified::Kind::K2sFolder => k2s_items(url, &mut batch).map(|(items, failed)| {
                partial = partial.take().or(failed);
                items
            }),
            crate::unified::Kind::TurbobitFolder => {
                turbobit_items(url, &mut batch).map(|(items, failed)| {
                    partial = partial.take().or(failed);
                    items
                })
            }
            crate::unified::Kind::GoFileShare => shared_folder(url, &mut batch),
            crate::unified::Kind::PixeldrainList
            | crate::unified::Kind::PixeldrainAltAlbum
            | crate::unified::Kind::PixeldrainDir => pixeldrain_items(url, selection),
            crate::unified::Kind::FilesterFolder => filester_items(url),
            crate::unified::Kind::XfsFolder => xfs_items(url, &mut batch).map(|(items, failed)| {
                partial = partial.take().or(failed);
                items
            }),
            crate::unified::Kind::GoogleDriveFolder => {
                googledrive_items(url, &mut batch).map(|(items, failed)| {
                    partial = partial.take().or(failed);
                    items
                })
            }
            crate::unified::Kind::MediafireFolder => {
                mediafire_items(url, &mut batch).map(|(items, failed)| {
                    partial = partial.take().or(failed);
                    items
                })
            }
            crate::unified::Kind::DecrypterContainer => {
                decrypter_items(url, &mut batch).map(|(items, failed)| {
                    partial = partial.take().or(failed);
                    items
                })
            }
            _ => album_links(url).map(plain),
        };
        match found {
            Ok(items) => {
                let source = crate::unified::key(url);
                if !items.iter().any(|i| crate::unified::key(&i.url) == source) {
                    expanded.push(url.clone());
                }
                record_folder(kind, &items, url, &mut batch);
                Ok(items)
            }
            Err(error) => {
                batch.fail(url, &error);
                let restriction = crate::diagnostics::restriction(&error);
                partial.get_or_insert(error);
                Ok::<_, Error>(vec![failed_folder(url, &batch, restriction)])
            }
        }
    });
    if !json {
        println!("{}", gathered.summary);
    }
    remember_cyberfile(root, &crawled).await?;
    batch.duplicates += gathered.summary.duplicates;
    let mut items = gathered.urls;
    for item in &mut items {
        if let Some(err) = providers::enrich(item, &mut batch)
            && !is_soft_enrich_error(&err)
        {
            partial.get_or_insert(err);
        }
    }
    collect(root, items, &mut batch).await?;
    replace_stale(root, &expanded, &mut batch).await?;
    crate::grabber::stage_media(root, &crate::grabber::media_candidates(text), &mut batch).await?;
    if json {
        batch.emit()?;
    }
    gathered.failure.or(partial).map_or(Ok(()), Err)
}

fn is_soft_enrich_error(err: &Error) -> bool {
    matches!(
        err,
        Error::Kvs(_)
            | Error::Streamcash(_)
            | Error::Xfs(_)
            | Error::Templates(_)
            | Error::Hosts(_)
    )
}

fn failed_folder(
    url: &Url,
    batch: &crate::grabber::Batch,
    restriction: Option<jd_download::providers::Restriction>,
) -> Collected {
    let mut meta = jd_download::linkmeta::Meta::listed(
        jd_download::collection::ProviderKind::detect(url).label(),
        None,
        None,
    )
    .with_source(url);
    meta.availability = jd_download::linkmeta::Availability::Error;
    meta.reason = batch.failures.last().map(|f| f.reason.clone());
    meta.restriction = restriction;
    Collected {
        url: url.clone(),
        folder: None,
        meta: Some(meta),
    }
}

async fn replace_stale(root: &Path, expanded: &[Url], batch: &mut crate::grabber::Batch) -> Result {
    if expanded.is_empty() {
        return Ok(());
    }
    let inbox = Inbox::open(&root.join("links.db")).await?;
    let urls = inbox.list().await?;
    let wanted: std::collections::HashSet<String> =
        expanded.iter().map(crate::unified::key).collect();
    let ids: Vec<u64> = (1u64..)
        .zip(&urls)
        .filter(|(_, u)| wanted.contains(&crate::unified::key(u)))
        .map(|(id, _)| id)
        .collect();
    if !ids.is_empty() {
        bulk::remove(&inbox, &ids).await?;
        forget_meta(root, &urls, &ids).await?;
        batch.replaced += ids.len();
    }
    Ok(())
}

pub(crate) struct Collected {
    url: Url,
    folder: Option<String>,
    meta: Option<jd_download::linkmeta::Meta>,
}

impl From<Url> for Collected {
    fn from(url: Url) -> Self {
        Self {
            url,
            folder: None,
            meta: None,
        }
    }
}

impl crate::unified::Item for Collected {
    fn url(&self) -> &Url {
        &self.url
    }
}

fn plain(urls: Vec<Url>) -> Vec<Collected> {
    urls.into_iter().map(Collected::from).collect()
}

fn folder_of(folder: &[String]) -> Option<String> {
    (!folder.is_empty()).then(|| folder.join("/"))
}

fn shared_folder(url: &Url, batch: &mut crate::grabber::Batch) -> Result<Vec<Collected>> {
    let crawl = jd_download::gofile::collect_partial(url)?;
    let source = jd_download::linkmeta::safe_source(url).unwrap_or_default();
    for (path, error) in &crawl.failures {
        batch.failures.push(crate::grabber::Failure {
            source: source.clone(),
            reason: format!("subfolder {}: {error}", path.join("/")),
        });
    }
    batch.folders.push(crate::grabber::Folder {
        source,
        files: crawl.entries.len(),
        failed_subfolders: crawl.failures.len(),
    });
    Ok(gofile_collected(url, crawl.entries))
}

fn saved_gofile(
    share: &Url,
    text: &str,
    batch: &mut crate::grabber::Batch,
) -> Result<Vec<Collected>> {
    use jd_download::linkmeta::Meta;
    let saved = jd_download::gofile::parse_listing(share, text)?;
    batch.folders.push(crate::grabber::Folder {
        source: jd_download::linkmeta::safe_source(share).unwrap_or_default(),
        files: saved.entries.len(),
        failed_subfolders: 0,
    });
    let mut items = gofile_collected(share, saved.entries);
    for (url, path) in saved.subfolders {
        let mut meta = Meta::listed("gofile", None, None)
            .with_folder(&path)
            .with_source(&url);
        meta.reason = Some(
            "Subfolder is not part of the saved listing. Use Expand folder to crawl it online."
                .to_owned(),
        );
        items.push(Collected {
            url,
            folder: None,
            meta: Some(meta),
        });
    }
    Ok(items)
}

fn gofile_collected(share: &Url, entries: Vec<jd_download::gofile::Entry>) -> Vec<Collected> {
    entries
        .into_iter()
        .map(|entry| {
            let mut meta = jd_download::linkmeta::Meta::listed(
                "gofile",
                Some(entry.name),
                entry.size.filter(|s| *s > 0),
            )
            .with_folder(&entry.folder)
            .with_source(share)
            .with_checksum("md5", entry.md5.as_deref())
            .online();
            meta.provider_id = Some(entry.id);
            meta.flagged = entry.flagged;
            Collected {
                folder: folder_of(&entry.folder),
                url: entry.stored,
                meta: Some(meta),
            }
        })
        .collect()
}

fn pixeldrain_items(
    url: &Url,
    selection: jd_download::pixeldrain::Selection,
) -> Result<Vec<Collected>> {
    Ok(jd_download::pixeldrain::collect(url, selection)?
        .into_iter()
        .map(|entry| {
            let mut meta = jd_download::linkmeta::Meta::listed(
                "pixeldrain",
                Some(entry.name),
                entry.size.filter(|s| *s > 0),
            )
            .with_folder(&entry.folder)
            .with_source(url)
            .with_checksum("sha256", entry.sha256.as_deref())
            .online();
            meta.flagged = entry.abused;
            Collected {
                folder: folder_of(&entry.folder),
                url: entry.stored,
                meta: Some(meta),
            }
        })
        .collect())
}

impl From<jd_download::cyberfile::Entry> for Collected {
    fn from(entry: jd_download::cyberfile::Entry) -> Self {
        let meta = jd_download::linkmeta::Meta::listed("cyberfile", entry.name, entry.size)
            .with_folder(&entry.folder)
            .online();
        Self {
            folder: folder_of(&entry.folder),
            url: entry.stored,
            meta: Some(meta),
        }
    }
}

impl From<jd_download::k2s::Entry> for Collected {
    fn from(entry: jd_download::k2s::Entry) -> Self {
        use jd_download::{k2s::Access, providers::Restriction};
        let mut meta =
            jd_download::linkmeta::Meta::listed("keep2share", Some(entry.name), entry.size)
                .with_folder(&entry.folder);
        if let Some(md5) = entry.md5 {
            meta.checksum = jd_download::linkmeta::Checksum::new("md5", &md5);
        }
        if entry.available {
            meta = meta.online();
            meta.restriction = match entry.access {
                Access::Public => None,
                Access::Premium => Some(Restriction::Premium),
                Access::Private => Some(Restriction::Private),
            };
            if let Some(r) = meta.restriction {
                meta.availability = jd_download::linkmeta::Availability::Error;
                meta.reason = Some(r.label().into());
            }
        } else {
            meta.availability = jd_download::linkmeta::Availability::Offline;
            meta.reason = Some("Keep2Share file is offline".to_owned());
            meta.restriction = Some(Restriction::Removed);
        }
        Self {
            folder: folder_of(&entry.folder),
            url: entry.stored,
            meta: Some(meta),
        }
    }
}

impl From<jd_download::turbobit::Entry> for Collected {
    fn from(entry: jd_download::turbobit::Entry) -> Self {
        let mut meta =
            jd_download::linkmeta::Meta::listed("turbobit", Some(entry.name), entry.estimated_size)
                .with_folder(&entry.folder)
                .online();
        if entry.estimated_size.is_some() {
            meta.estimated = true;
            meta.reason = Some("estimated size from folder listing".to_owned());
        }
        Self {
            folder: folder_of(&entry.folder),
            url: entry.stored,
            meta: Some(meta),
        }
    }
}

async fn remote_api_page(root: &Path, url: &Url) -> Option<Result> {
    let batch = &mut crate::grabber::Batch::default();
    let found = if jd_download::k2s::is_folder(url) {
        k2s_items(url, batch)
    } else if jd_download::turbobit::is_folder(url) {
        turbobit_items(url, batch)
    } else if jd_download::k2s::is_file(url) || jd_download::turbobit::is_file(url) {
        return Some(collect(root, vec![url.clone().into()], batch).await);
    } else {
        return None;
    };
    Some(
        async {
            let (items, partial) = found?;
            collect(root, items, batch).await?;
            partial.map_or(Ok(()), Err)
        }
        .await,
    )
}

fn finish_folder(
    limit: Option<(&Url, Error)>,
    mut items: Vec<Collected>,
    failures: impl Iterator<Item = (Url, Error)>,
    partial: Option<Error>,
    batch: &mut crate::grabber::Batch,
) -> (Vec<Collected>, Option<Error>) {
    for (url, err) in failures {
        batch.fail(&url, &err);
        items.push(failed_folder(
            &url,
            batch,
            crate::diagnostics::restriction(&err),
        ));
    }
    if let Some((source, err)) = limit
        && !items.iter().any(|item| item.url == *source)
    {
        batch.fail(source, &err);
        items.push(failed_folder(
            source,
            batch,
            crate::diagnostics::restriction(&err),
        ));
    }
    (items, partial)
}

fn k2s_items(
    url: &Url,
    batch: &mut crate::grabber::Batch,
) -> Result<(Vec<Collected>, Option<Error>)> {
    use jd_download::k2s::{Error as Host, collect};
    let crawl = collect(url, &CancelToken::default())?;
    let partial = if crawl.failures.is_empty() {
        crawl.truncated.then(|| Host::Limit.into())
    } else {
        Some(Host::Partial(crawl.failures.len()).into())
    };
    Ok(finish_folder(
        crawl.truncated.then(|| (url, Host::Limit.into())),
        crawl.entries.into_iter().map(Collected::from).collect(),
        crawl.failures.into_iter().map(|f| (f.url, f.error.into())),
        partial,
        batch,
    ))
}
fn turbobit_items(
    url: &Url,
    batch: &mut crate::grabber::Batch,
) -> Result<(Vec<Collected>, Option<Error>)> {
    use jd_download::turbobit::{Error as Host, collect};
    let crawl = collect(url, &CancelToken::default())?;
    let partial = if crawl.failures.is_empty() {
        crawl.truncated.then(|| Host::Limit.into())
    } else {
        Some(Host::Partial(crawl.failures.len()).into())
    };
    Ok(finish_folder(
        crawl.truncated.then(|| (url, Host::Limit.into())),
        crawl.entries.into_iter().map(Collected::from).collect(),
        crawl.failures.into_iter().map(|f| (f.url, f.error.into())),
        partial,
        batch,
    ))
}
type Crawled = (Vec<jd_download::cyberfile::Entry>, Option<Error>);

fn cyberfile_items(url: &Url) -> Result<Crawled> {
    use jd_download::cyberfile::{Error as Cyberfile, collect};
    let crawl = collect(url, crate::secrets::book(), &CancelToken::default())?;
    for entry in &crawl.entries {
        if let Some(origin) = entry.unlocked_by {
            println!("cyberfile-protected {} {origin}", entry.stored);
        }
    }
    for failure in &crawl.failures {
        eprintln!(
            "cyberfile: folder {:?} failed: {}",
            failure.folder.join("/"),
            failure.error
        );
    }
    let partial = if !crawl.failures.is_empty() {
        Some(Cyberfile::Partial(crawl.failures.len()).into())
    } else if crawl.truncated {
        eprintln!("cyberfile: collection stopped at import bounds");
        Some(Cyberfile::Limit.into())
    } else {
        None
    };
    Ok((crawl.entries, partial))
}

async fn remember_cyberfile(root: &Path, entries: &[jd_download::cyberfile::Entry]) -> Result {
    if entries.is_empty() {
        return Ok(());
    }
    let store = collection::facts(root).await?;
    let now = std::time::SystemTime::UNIX_EPOCH
        .elapsed()
        .map_or(0, |d| d.as_secs());
    for entry in entries {
        let known = jd_download::collection::facts::Facts {
            filename: entry
                .name
                .clone()
                .filter(|n| jd_download::publish::validate_name(n).is_ok()),
            size: entry.size,
            available: true,
            sha256: None,
            checked_at: now,
        };
        store
            .record(entry.stored.as_str(), &known)
            .await
            .map_err(|e| io::Error::other(e.to_string()))?;
    }
    Ok(())
}

fn decrypter_items(
    url: &Url,
    batch: &mut crate::grabber::Batch,
) -> Result<(Vec<Collected>, Option<Error>)> {
    let label = url
        .host_str()
        .and_then(jd_download::providers::host_provider)
        .map_or("decrypters", jd_download::collection::ProviderKind::label);
    let output = jd_download::decrypters::crawl_recursive(
        url,
        &jd_download::crawl::Options::default(),
        jd_download::decrypters::DEFAULT_MAX_DEPTH,
        &CancelToken::default(),
    )?;
    let partial = output.partial.map(Error::from);
    if let Some(ref err) = partial {
        batch.fail(url, err);
    }
    let root_pkg = output.package.as_deref();
    let items = output
        .items
        .into_iter()
        .map(|entry| {
            let mut folder_parts: Vec<String> = Vec::new();
            if let Some(pkg) = entry.package.as_deref().or(root_pkg) {
                folder_parts.push(pkg.to_owned());
            }
            if let Some(sub) = entry.subdir.as_deref() {
                for seg in sub.split('/').filter(|s| !s.is_empty()) {
                    folder_parts.push(seg.to_owned());
                }
            }
            let mut meta = jd_download::linkmeta::Meta::listed(label, entry.name, entry.size)
                .with_folder(&folder_parts)
                .with_source(url)
                .online();
            meta.estimated = meta.size.is_some();
            Collected {
                folder: folder_of(&folder_parts),
                url: entry.url,
                meta: Some(meta),
            }
        })
        .collect();
    Ok((items, partial))
}

fn xfs_items(
    url: &Url,
    batch: &mut crate::grabber::Batch,
) -> Result<(Vec<Collected>, Option<Error>)> {
    use jd_download::xfs::{Error as Xfs, collect};
    let label = url
        .host_str()
        .and_then(jd_download::providers::host_provider)
        .map_or("direct", jd_download::collection::ProviderKind::label);
    let crawl = collect(url, &CancelToken::default())?;
    for failure in &crawl.failures {
        eprintln!(
            "{label}: folder {:?} failed: {}",
            failure.folder.join("/"),
            failure.error
        );
    }
    let partial = if !crawl.failures.is_empty() {
        Some(Xfs::Partial(crawl.failures.len()).into())
    } else if crawl.truncated {
        eprintln!("{label}: collection stopped at import bounds");
        Some(Xfs::Limit.into())
    } else {
        None
    };
    let items = crawl
        .entries
        .into_iter()
        .map(|entry| {
            let mut meta = jd_download::linkmeta::Meta::listed(label, entry.name, entry.size)
                .with_folder(&entry.folder)
                .with_source(url)
                .online();
            meta.estimated = meta.size.is_some();
            Collected {
                folder: folder_of(&entry.folder),
                url: entry.stored,
                meta: Some(meta),
            }
        })
        .collect();
    Ok(finish_folder(
        crawl.truncated.then(|| (url, Xfs::Limit.into())),
        items,
        crawl.failures.into_iter().map(|f| (f.url, f.error.into())),
        partial,
        batch,
    ))
}

fn googledrive_items(
    url: &Url,
    batch: &mut crate::grabber::Batch,
) -> Result<(Vec<Collected>, Option<Error>)> {
    let crawl = jd_download::googledrive::collect(url, &CancelToken::default())?;
    let mut out: Vec<Collected> = crawl
        .entries
        .into_iter()
        .map(|entry| {
            let mut meta = jd_download::linkmeta::Meta::listed(
                "google_drive",
                Some(entry.name),
                entry.size.filter(|s| *s > 0),
            )
            .with_folder(&entry.folder)
            .with_source(url)
            .with_checksum("md5", entry.md5.as_deref())
            .with_checksum("sha256", entry.sha256.as_deref());
            if let Some(mime) = entry.mime {
                meta.mime = Some(mime);
            }
            if entry.can_download {
                meta = meta.online();
            } else {
                meta.availability = jd_download::linkmeta::Availability::Offline;
                meta.reason = Some("download disabled by owner".to_owned());
                meta.restriction = Some(jd_download::providers::Restriction::Private);
            }
            Collected {
                folder: folder_of(&entry.folder),
                url: entry.stored,
                meta: Some(meta),
            }
        })
        .collect();
    let mut partial = None;
    for (failed_url, err) in crawl.failures {
        let cli_err = Error::GoogleDrive(err);
        batch.fail(&failed_url, &cli_err);
        let restriction = crate::diagnostics::restriction(&cli_err);
        out.push(failed_folder(&failed_url, batch, restriction));
        partial.get_or_insert(cli_err);
    }
    Ok((out, partial))
}

fn mediafire_items(
    url: &Url,
    batch: &mut crate::grabber::Batch,
) -> Result<(Vec<Collected>, Option<Error>)> {
    let crawl = jd_download::mediafire::collect(url, &CancelToken::default())?;
    let mut out: Vec<Collected> = crawl
        .entries
        .into_iter()
        .map(|entry| {
            let mut meta = jd_download::linkmeta::Meta::listed(
                "mediafire",
                Some(entry.name),
                entry.size.filter(|s| *s > 0),
            )
            .with_folder(&entry.folder)
            .with_source(url)
            .with_checksum("md5", entry.md5.as_deref())
            .with_checksum("sha256", entry.sha256.as_deref());
            if entry.private {
                meta.availability = jd_download::linkmeta::Availability::Offline;
                meta.reason = Some("private file".to_owned());
                meta.restriction = Some(jd_download::providers::Restriction::Private);
            } else if entry.password_protected {
                meta.availability = jd_download::linkmeta::Availability::Offline;
                meta.reason = Some("password required".to_owned());
                meta.restriction = Some(jd_download::providers::Restriction::Password);
            } else {
                meta = meta.online();
            }
            Collected {
                folder: folder_of(&entry.folder),
                url: entry.stored,
                meta: Some(meta),
            }
        })
        .collect();
    let mut partial = None;
    for (failed_url, err) in crawl.failures {
        let cli_err = Error::Mediafire(err);
        batch.fail(&failed_url, &cli_err);
        let restriction = crate::diagnostics::restriction(&cli_err);
        out.push(failed_folder(&failed_url, batch, restriction));
        partial.get_or_insert(cli_err);
    }
    Ok((out, partial))
}

fn filester_items(url: &Url) -> Result<Vec<Collected>> {
    Ok(jd_download::filester::collect(url)?
        .into_iter()
        .map(|entry| {
            let meta = jd_download::linkmeta::Meta::listed(
                "filester",
                Some(entry.name),
                entry.size.filter(|s| *s > 0),
            )
            .with_folder(&entry.folder)
            .with_source(url)
            .with_checksum("sha256", entry.sha256.as_deref())
            .online();
            Collected {
                folder: folder_of(&entry.folder),
                url: entry.stored,
                meta: Some(meta),
            }
        })
        .collect())
}

async fn collect(root: &Path, items: Vec<Collected>, batch: &mut crate::grabber::Batch) -> Result {
    let registry = commands::registry()?;
    let rules = collection::Rules::load(root).await?;
    let _guard = collection::Guard::acquire(root, collection::FILTERED_LOCK_NAME)?;
    let mut seen = crate::collection_cli::snapshot(root).await?.index;
    let mut filtered = collection::filtered(root)?;
    let before = filtered.len();
    let inbox = Inbox::open(&root.join("links.db")).await?;
    let mut duplicates = 0;
    let mut pending = Vec::new();
    let mut metas = Vec::new();
    for item in items {
        let meta = item.meta;
        let url = if jd_download::pixeldrain::is_alt_album(&item.url)
            || jd_download::pixeldrain::has_selected_item(&item.url)
        {
            item.url.clone()
        } else if jd_download::pixeldrain::is_entry(&item.url) {
            jd_download::pixeldrain::canonical(&item.url).unwrap_or(item.url)
        } else if let Some(canon) = canonical_file(&item.url)
            .filter(|_| !jd_download::xfs::is_folder(&item.url))
            .or_else(|| jd_download::decrypters::canonical(&item.url))
        {
            canon
        } else {
            registry.resolve(&item.url, &CancelToken::default())?.url
        };

        match rules.filter(&url)? {
            collection::Verdict::Allowed => (),
            collection::Verdict::Filtered(entry) => {
                if !filtered.contains(&entry) {
                    filtered.push(entry);
                }
                continue;
            }
            collection::Verdict::Rejected(reason) => {
                eprintln!("rejected {url}: {reason}");
                continue;
            }
        }
        if let Some(meta) = meta {
            let meta = meta.sanitized();
            if providers::supported(&url)
                && meta.availability == jd_download::linkmeta::Availability::Online
            {
                providers::file_rules(&rules, &url, &meta, &mut filtered)?;
            }
            metas.push((url.as_str().to_owned(), meta));
        }
        match crate::collection_cli::classify(&seen, &url) {
            crate::collection_cli::Classified::InInbox => {
                batch.refreshed += 1;
                continue;
            }
            crate::collection_cli::Classified::Duplicate(entry) => {
                eprintln!(
                    "duplicate {}: {}",
                    url,
                    entry.reason.as_deref().unwrap_or_default()
                );
                if !filtered.iter().any(|f| f.url == entry.url) {
                    filtered.push(entry);
                }
                duplicates += 1;
                continue;
            }
            crate::collection_cli::Classified::Fresh(hints) => {
                for hint in hints {
                    eprintln!("note {url}: {hint}");
                }
            }
        }
        seen.insert(jd_download::collection::identity::Record {
            place: jd_download::collection::identity::Place::Inbox,
            reference: 0,
            state: None,
            evidence: jd_download::collection::identity::Evidence {
                url: Some(url.clone()),
                ..Default::default()
            },
        });
        pending.push((url, item.folder));
    }
    let count = inbox.insert_many(&pending).await?;
    remember_listing(root, &metas).await?;
    record_link_attention(root, &inbox, &metas).await;
    batch.added += count;
    batch.duplicates += duplicates;
    batch.filtered += filtered.len() - before;
    println!("Collected {count} new links");
    if duplicates > 0 {
        println!("Duplicates {duplicates} moved to filtered links");
    }
    if filtered.len() != before {
        collection::save_filtered(root, &filtered)?;
        println!("Filtered {} links", filtered.len() - before);
    }
    Ok(())
}

async fn record_link_attention(
    root: &Path,
    inbox: &Inbox,
    metas: &[(String, jd_download::linkmeta::Meta)],
) {
    if !metas.iter().any(|(_, m)| m.restriction.is_some()) {
        return;
    }
    let Ok(links) = inbox.list().await else {
        return;
    };
    let by_url: std::collections::HashMap<&str, u64> = links
        .iter()
        .enumerate()
        .filter_map(|(idx, url)| u64::try_from(idx + 1).ok().map(|id| (url.as_str(), id)))
        .collect();
    let now = jd_download::attention::now_ms();
    for (url, meta) in metas {
        if let Some(restriction) = meta.restriction
            && let Some(&link_id) = by_url.get(url.as_str())
        {
            let det = crate::attention::detection_from_restriction(
                restriction,
                meta.reason
                    .as_deref()
                    .unwrap_or_else(|| restriction.label()),
            );
            if det.kind.needs_attention() {
                let _ = jd_download::attention::record(
                    root,
                    jd_download::attention::NewAttention {
                        subject: jd_download::attention::Subject::Link(link_id),
                        provider: meta.provider.clone(),
                        source_url: url.clone(),
                        filename: meta.name.clone(),
                        expected_size: meta.size,
                        expected_sha256: None,
                        expected_md5: None,
                        detection: det,
                        retry_after_ms: None,
                        ttl_ms: None,
                    },
                    now,
                );
            }
        }
    }
}

async fn remember_listing(root: &Path, metas: &[(String, jd_download::linkmeta::Meta)]) -> Result {
    use jd_download::linkmeta::{Availability, FILE, MetaStore};
    if metas.is_empty() {
        return Ok(());
    }
    MetaStore::open(&root.join(FILE))
        .await?
        .put_many(metas)
        .await?;
    let listed: Vec<_> = metas
        .iter()
        .filter(|(_, m)| m.availability == Availability::Online && m.provider != "cyberfile")
        .collect();
    if listed.is_empty() {
        return Ok(());
    }
    let store = collection::facts(root).await?;
    for (url, meta) in listed {
        let known = jd_download::collection::facts::Facts {
            filename: meta.name.clone(),
            size: meta.size.filter(|_| !meta.estimated),
            available: true,
            sha256: meta
                .checksum
                .as_ref()
                .filter(|c| c.kind == "sha256")
                .map(|c| c.hex.clone()),
            checked_at: meta.discovered_ms / 1000,
        };
        store
            .record(url, &known)
            .await
            .map_err(|e| io::Error::other(e.to_string()))?;
    }
    Ok(())
}

fn promotable(root: &Path, urls: &[Url], ids: Vec<u64>) -> Result<Vec<u64>> {
    let entries = collection::filtered(root)?;
    let blocked = collection::filtered_urls(&entries);
    Ok(ids
        .into_iter()
        .filter(|id| match link(urls, *id) {
            Ok(url) if blocked.contains(url.as_str()) => {
                eprintln!("link {id}: filtered; use restore-filtered to queue it");
                false
            }
            _ => true,
        })
        .collect())
}

async fn filtered(root: &Path, command: Command) -> Result {
    let _guard = collection::Guard::acquire(root, collection::FILTERED_LOCK_NAME)?;
    let mut entries = collection::filtered(root)?;
    match command {
        Command::RestoreFiltered(spec) => {
            let urls = entries
                .iter()
                .map(|entry| Url::parse(&entry.url).map_err(|_| Error::Url))
                .collect::<Result<Vec<_>>>()?;
            let ids = bulk::select(&urls, &spec)?;
            let inbox = Inbox::open(&root.join("links.db")).await?;
            let facts = collection::facts(root).await?;
            let mut restored = 0;
            for id in &ids {
                let url = link(&urls, *id)?;
                let index = usize::try_from(*id - 1).map_err(|_| Error::Usage)?;
                if let Some(entry) = entries.get(index)
                    && entry.pass.as_deref() != Some("duplicate")
                {
                    facts
                        .set_bypass(url.as_str(), &entry.rule_id)
                        .await
                        .map_err(|e| io::Error::other(e.to_string()))?;
                }
                let added = inbox.insert(url).await?;
                let kept = entries
                    .get(index)
                    .is_some_and(|e| e.pass.as_deref() == Some("file"));
                restored += usize::from(added || kept);
            }
            let mut index = 0u64;
            entries.retain(|_| {
                index += 1;
                !ids.contains(&index)
            });
            collection::save_filtered(root, &entries)?;
            println!("Restored {restored} links");
        }
        Command::ClearFiltered => {
            let inbox = Inbox::open(&root.join("links.db")).await?;
            let held = inbox.list().await?;
            let checked: std::collections::HashSet<&str> = entries
                .iter()
                .filter(|e| e.pass.as_deref() == Some("file"))
                .map(|e| e.url.as_str())
                .collect();
            let ids: Vec<u64> = (1..)
                .zip(&held)
                .filter(|(_, url)| checked.contains(url.as_str()))
                .map(|(id, _)| id)
                .collect();
            if !ids.is_empty() {
                bulk::remove(&inbox, &ids).await?;
            }
            collection::save_filtered(root, &[])?;
            println!("Cleared {} filtered links", entries.len());
        }
        _ => {
            for (id, entry) in entries.iter().enumerate() {
                println!("{} {} {}", id + 1, entry.url, entry.rule_name);
            }
        }
    }
    Ok(())
}

type ResolvedSource = (
    Url,
    Option<PathBuf>,
    Option<jd_download::folderwatch::StagedDestination>,
);

async fn resolve_source(root: &Path, source: Source, explicit: bool) -> Result<ResolvedSource> {
    match source {
        Source::Url(url) => Ok((url, None, None)),
        Source::Link(id) => {
            let inbox = Inbox::open(&root.join("links.db")).await?;
            let index = usize::try_from(id.saturating_sub(1)).map_err(|_| commands::Error::Id)?;
            let mut folder = inbox.folders().await?.get(index).cloned().flatten();
            let resolved = link(&inbox.list().await?, id)?.clone();
            let staged = if !explicit && root.join("folderwatch.db").exists() {
                jd_download::folderwatch::WatchStore::open(&root.join("folderwatch.db"))
                    .await?
                    .staged_destination(resolved.as_str())
                    .await?
            } else {
                None
            };
            if folder.is_none()
                && let Some(dest) = staged.as_ref().and_then(|s| s.destination_dir.clone())
            {
                folder = Some(dest);
            }
            Ok((resolved, folder, staged))
        }
    }
}

async fn clear_staged_watch(
    root: &Path,
    staged: Option<&jd_download::folderwatch::StagedDestination>,
) {
    if let Some(staged) = staged
        && let Ok(store) =
            jd_download::folderwatch::WatchStore::open(&root.join("folderwatch.db")).await
    {
        let _ = store.clear_staged_destination(&staged.url).await;
    }
}

async fn enqueue(
    root: &Path,
    catalog: &Catalog,
    source: Source,
    output: Option<PathBuf>,
    digest: Option<Digest>,
    package: Option<String>,
) -> Result<Job> {
    let explicit = output.is_some();
    let (url, folder, staged_watch) = resolve_source(root, source, explicit).await?;
    let placement = if explicit || package.is_some() {
        None
    } else {
        Some(placement_for(root, &url).await?)
    };
    let (package, folder, renamed) = placed(root, placement.as_ref(), package, folder).await?;
    let variant = providers::listed_variant(root, &url).await?;
    let page = stored_page(&url);
    let url = resolve_page(url)?;
    let plan = providers::plan(&url.stored)?;
    let digest = digest.or(url.digest);
    let mut output = output
        .or(renamed)
        .or_else(|| url.filename.clone().map(PathBuf::from))
        .or_else(|| url.dynamic.as_ref().map(|file| PathBuf::from(file.name())))
        .or_else(|| plan.filename.map(PathBuf::from))
        .or_else(|| jd_download::bunkr::name(&url.stored).map(PathBuf::from))
        .or_else(|| header_name(&url.stored))
        .ok_or(commands::Error::Filename)?;
    let folder = folder.filter(|_| !explicit).unwrap_or_default();
    let url = page.unwrap_or(plan.url);
    let priority = placement.as_ref().map_or(0, |p| p.priority);
    let priority = if priority == 0 {
        staged_watch.as_ref().and_then(|s| s.priority).unwrap_or(0)
    } else {
        priority
    };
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
        output = package.folder.join(&folder).join(output);
        Some((packages, name))
    } else {
        output = folder.join(output);
        None
    };
    if !folder.as_os_str().is_empty()
        && let Some(parent) = output.parent()
    {
        let auth = authorized_destinations(root, binding.as_ref().map(|(_, n)| n.as_str())).await?;
        jd_download::destination::ensure_safe_subdir(&auth, root, parent, None)?;
    }
    let slot = reserve(&output)?;
    if slot.path().starts_with(root.canonicalize()?) {
        return Err(Error::Path);
    }
    let job = catalog.add(url.as_str(), slot.path(), digest).await?;
    clear_staged_watch(root, staged_watch.as_ref()).await;
    let dir = directory(&root.join(job.id.0.to_string()))?;
    if let Some(variant) = variant
        && let Err(error) = providers::pin(&dir, &variant)
    {
        catalog
            .transition(job.id, job.state, State::Cancelled)
            .await?;
        return Err(error);
    }

    if let Some((packages, name)) = binding
        && let Err(error) = packages.bind(job.id, &name).await
    {
        catalog
            .transition(job.id, job.state, State::Cancelled)
            .await?;
        return Err(error.into());
    }
    if let Some(extract) = placement.as_ref().and_then(|p| p.extraction) {
        remember_extraction(root, job.id, extract).await?;
    }
    if priority != 0 {
        let store = jd_download::live_queue::LiveQueueStore::open(&root.join("live_queue.db"))
            .await
            .map_err(io::Error::other)?;
        let name = package_name(root, job.id)
            .await?
            .unwrap_or_else(|| crate::activation::VARIOUS.to_owned());
        store
            .ensure_job(
                job.id,
                &name,
                jd_download::live_queue::Priority::from_signed(priority),
            )
            .await
            .map_err(io::Error::other)?;
    }
    Ok(job)
}

async fn placement_for(root: &Path, url: &Url) -> Result<collection::Placement> {
    let known = collection::facts(root)
        .await?
        .get(url.as_str())
        .await
        .map_err(|e| io::Error::other(e.to_string()))?;
    collection::Rules::load(root)
        .await?
        .place_known(url, known.as_ref())
}

async fn remember_extraction(root: &Path, job: JobId, extract: bool) -> Result {
    collection::facts(root)
        .await?
        .set_extraction(job.0, extract)
        .await
        .map_err(|e| io::Error::other(e.to_string()).into())
}

async fn package_name(root: &Path, job: JobId) -> Result<Option<String>> {
    Ok(Packages::open(&root.join("packages.db"))
        .await?
        .assignments()
        .await?
        .remove(&job)
        .map(|p| p.name))
}

async fn authorized_destinations(root: &Path, package_name: Option<&str>) -> Result<Vec<PathBuf>> {
    let mut roots = Vec::new();
    let packages = Packages::open(&root.join("packages.db")).await?;
    let list = packages.list().await?;
    if let Some(name) = package_name
        && let Some(pkg) = list.iter().find(|p| p.name == name)
    {
        roots.push(pkg.folder.clone());
        return Ok(roots);
    }
    if let Ok(raw) = fs::read_to_string(root.join("desktop-settings.json"))
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
        && let Some(dir) = val.get("directory").and_then(serde_json::Value::as_str)
        && !dir.is_empty()
    {
        roots.push(PathBuf::from(dir));
    }
    roots.push(env::current_dir()?);
    for pkg in list {
        roots.push(pkg.folder);
    }
    Ok(roots)
}

async fn placed(
    root: &Path,
    placement: Option<&collection::Placement>,
    package: Option<String>,
    folder: Option<PathBuf>,
) -> Result<(Option<String>, Option<PathBuf>, Option<PathBuf>)> {
    let Some(placement) = placement else {
        return Ok((package, folder, None));
    };
    let renamed = placement
        .filename
        .clone()
        .filter(|name| name.file_name() == Some(name.as_os_str()));
    let Some(name) = placement.package.clone() else {
        let combined = match (&placement.folder, folder) {
            (Some(base), Some(sub)) => Some(base.join(sub)),
            (Some(base), None) => Some(base.clone()),
            (None, sub) => sub,
        };
        let resolved = match combined {
            Some(target) => {
                let auth = authorized_destinations(root, None).await?;
                Some(jd_download::destination::ensure_safe_subdir(
                    &auth, root, &target, None,
                )?)
            }
            None => None,
        };
        return Ok((None, resolved, renamed));
    };
    let packages = Packages::open(&root.join("packages.db")).await?;
    let exists = packages.list().await?.iter().any(|p| p.name == name);
    if !exists {
        let Some(raw_base) = placement.folder.clone() else {
            eprintln!("packagizer: package {name} does not exist and has no folder");
            return Ok((None, folder, renamed));
        };
        let auth = authorized_destinations(root, None).await?;
        let base = jd_download::destination::ensure_safe_subdir(&auth, root, &raw_base, None)?;
        packages
            .add(&Package {
                name: name.clone(),
                folder: base,
                priority: 0,
            })
            .await?;
    }
    Ok((Some(name), folder, renamed))
}

fn record_folder(
    kind: crate::unified::Kind,
    items: &[Collected],
    url: &Url,
    batch: &mut crate::grabber::Batch,
) {
    if !matches!(kind, crate::unified::Kind::GoFileShare) {
        let failed = items
            .iter()
            .filter(|i| {
                jd_download::providers::classify(&i.url).kind
                    == jd_download::providers::LinkKind::Container
            })
            .count();
        batch.folders.push(crate::grabber::Folder {
            source: jd_download::linkmeta::safe_source(url).unwrap_or_default(),
            files: items.len() - failed,
            failed_subfolders: failed,
        });
    }
}

#[cfg(test)]
mod bunkr_page_tests {
    use super::*;

    #[test]
    fn forced_allowance_stays_within_the_connection_budget() {
        assert_eq!(super::forced_extra(5, 3, 1), 5);
        assert_eq!(super::forced_extra(40, 250, 1), 6);
        assert_eq!(super::forced_extra(5, 256, 1), 0);
        assert_eq!(super::forced_extra(5, 16, 16), 0);
        assert_eq!(super::forced_extra(40, 10, 16), 6);
    }

    #[test]
    fn file_pages_keep_their_identity_for_restart() {
        for raw in [
            "https://bunkr.si/f/demo",
            "https://bunkr.cr/v/demo/",
            "https://bunkr.ac/i/demo",
        ] {
            let url = Url::parse(raw).unwrap();
            let page = stored_page(&url);
            assert!(page.as_ref().is_some_and(grab::is_file_page), "{raw}");
            let target = page.unwrap();
            assert_eq!(target.host_str(), Some("bunkr.cr"));
        }
        for raw in [
            "https://c1.bunkr.si/storage/demo.mp4",
            "https://example.test/f/demo",
            "https://bunkr.cr/a/album",
        ] {
            assert_eq!(stored_page(&Url::parse(raw).unwrap()), None, "{raw}");
        }
    }

    #[test]
    fn page_state_reports_maintenance_and_disabled() {
        assert!(page_state("<a id=download-btn data-id=4>ok</a>").is_ok());
        for (page, failure) in [
            (
                "<h1>Ongoing server maintenance</h1>",
                jd_download::bunkr::Failure::Maintenance,
            ),
            (
                "<div class='down_disabled'></div>",
                jd_download::bunkr::Failure::Disabled,
            ),
        ] {
            let error = page_state(page).err().map(|e| e.to_string());
            assert!(error.is_some_and(|e| e.contains(&failure.to_string())));
        }
    }
}
