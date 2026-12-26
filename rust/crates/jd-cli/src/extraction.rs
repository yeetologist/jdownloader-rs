use crate::{Error, commands};
use jd_download::{
    catalog::{Catalog, State},
    extraction::{
        Entry, Status,
        passwords::Book,
        run::{self, Drain, Environment, Summary},
        store::Store,
    },
};
use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

pub const USAGE: &str = "Usage: jd-cli [--state DIR] extraction list [--json]
       jd-cli [--state DIR] extraction settings [--concurrency N] [--cleanup keep|trash|delete]
             [--existing fail|skip|rename] [--template TEXT]
       jd-cli [--state DIR] extraction enqueue ARCHIVE [--package NAME] [--host NAME]
       jd-cli [--state DIR] extraction run [--passwords-stdin]
       jd-cli [--state DIR] extraction retry|cancel|remove ID";

fn store_path(root: &Path) -> PathBuf {
    root.join("extraction.db")
}

fn lock_path(root: &Path) -> PathBuf {
    root.join("extraction.lock")
}

fn text(value: Option<&OsString>) -> Result<&str, Error> {
    value
        .and_then(|value| value.to_str())
        .ok_or_else(|| commands::Error::Usage.into())
}

fn id(value: Option<&OsString>) -> Result<u64, Error> {
    text(value)?
        .parse()
        .map_err(|_| commands::Error::Usage.into())
}

fn pending(root: &Path) -> Vec<PathBuf> {
    if !root.join("catalog.db").exists() {
        return Vec::new();
    }
    let listed = run::block(async {
        let catalog = Catalog::open(&root.join("catalog.db")).await?;
        catalog.list().await
    });
    match listed {
        Ok(Ok(jobs)) => jobs
            .into_iter()
            .filter(|job| matches!(job.state, State::Queued | State::Running | State::Paused))
            .map(|job| job.output)
            .collect(),
        _ => Vec::new(),
    }
}

fn line(entry: &Entry) -> String {
    format!(
        "{}\t{}\t{}/{}\t{}\t{}\t{}",
        entry.id,
        entry.status,
        entry.processed,
        entry.total,
        entry.source.display(),
        entry
            .dest
            .as_deref()
            .map_or_else(|| "-".to_owned(), |dest| dest.display().to_string()),
        entry.detail
    )
}

fn json(entries: &[Entry]) -> String {
    let rows: Vec<serde_json::Value> = entries
        .iter()
        .map(|entry| {
            serde_json::json!({
                "id": entry.id,
                "status": entry.status.as_str(),
                "detail": entry.detail,
                "source": entry.source,
                "dest": entry.dest,
                "package": entry.package,
                "attempts": entry.attempts,
                "processed": entry.processed,
                "total": entry.total,
                "volumes": entry.identity.len(),
            })
        })
        .collect();
    serde_json::Value::Array(rows).to_string()
}

fn drain(root: &Path, book: &Book, stop: &(dyn Fn() -> bool + Sync)) -> Result<Summary, Error> {
    let Some(_lock) = run::lock(&lock_path(root))? else {
        return Ok(Summary::default());
    };
    let store = run::block(Store::open(&store_path(root)))??;
    let env = Environment::default();
    let settings = run::block(store.settings())??;
    run::recover(&store, &settings, &env)?;
    let list = || pending(root);
    Ok(Drain {
        store: &store,
        env: &env,
        book,
        pending: &list,
        stop,
    }
    .run()?)
}

fn settings(store: &Store, mut args: std::slice::Iter<'_, OsString>) -> Result<(), Error> {
    while let Some(flag) = args.next() {
        let key = match flag.to_str() {
            Some("--concurrency") => "concurrency",
            Some("--cleanup") => "cleanup",
            Some("--existing") => "existing",
            Some("--template") => "template",
            _ => return Err(commands::Error::Usage.into()),
        };
        run::block(store.set_setting(key, text(args.next())?))??;
    }
    let settings = run::block(store.settings())??;
    println!(
        "concurrency={} cleanup={} existing={} template={}",
        settings.concurrency,
        settings.cleanup.as_str(),
        jd_download::extraction::existing_as_str(settings.existing),
        settings.template
    );
    Ok(())
}

fn enqueue(store: &Store, mut args: std::slice::Iter<'_, OsString>) -> Result<(), Error> {
    let path = std::path::absolute(text(args.next())?)?;
    let (mut package, mut host) = (String::new(), String::new());
    while let Some(flag) = args.next() {
        match flag.to_str() {
            Some("--package") => text(args.next())?.clone_into(&mut package),
            Some("--host") => text(args.next())?.clone_into(&mut host),
            _ => return Err(commands::Error::Usage.into()),
        }
    }
    match run::enqueue(store, &path, &package, &host)? {
        Some(id) => println!("{id} queued for extraction"),
        None => return Err(jd_download::archive::Error::UnsupportedFormat.into()),
    }
    Ok(())
}

fn act(store: &Store, action: &str, id: u64) -> Result<(), Error> {
    match action {
        "retry" => {
            let entry = run::block(store.get(id))??;
            let from = [Status::Failed, Status::Cancelled, Status::Password];
            if !run::block(store.transition(id, &from, Status::Queued, "retry requested"))?? {
                println!("{id} {} not retryable", entry.status);
                return Err(jd_download::extraction::store::Error::Busy.into());
            }
            println!("{id} queued");
        }
        "cancel" => {
            let previous = run::block(store.request_cancel(id))??;
            println!("{id} cancel requested (was {previous})");
        }
        _ => {
            run::block(store.remove(id))??;
            println!("{id} removed");
        }
    }
    Ok(())
}

pub fn execute(root: &Path, args: &[OsString]) -> Result<(), Error> {
    let result = std::thread::scope(|scope| {
        scope
            .spawn(|| dispatch(root, args))
            .join()
            .unwrap_or(Err(Error::Failed))
    });
    if matches!(result, Err(Error::Command(commands::Error::Usage))) {
        eprintln!("{USAGE}");
    }
    result
}

fn dispatch(root: &Path, args: &[OsString]) -> Result<(), Error> {
    let mut iter = args.iter();
    let sub = text(iter.next())?;
    if sub == "run" {
        let book = match iter.next().map(|flag| flag.to_str()) {
            None => Book::default(),
            Some(Some("--passwords-stdin")) if iter.next().is_none() => {
                Book::read(io::stdin().lock())?
            }
            _ => return Err(commands::Error::Usage.into()),
        };
        let summary = drain(root, &book, &|| true)?;
        for (id, status) in &summary.finished {
            println!("{id} {status}");
        }
        return if summary.failed() {
            Err(Error::Failed)
        } else {
            Ok(())
        };
    }
    let store = run::block(Store::open(&store_path(root)))??;
    match sub {
        "list" => {
            let entries = run::block(store.list())??;
            match iter.next().map(|flag| flag.to_str()) {
                None => entries.iter().for_each(|entry| println!("{}", line(entry))),
                Some(Some("--json")) => println!("{}", json(&entries)),
                _ => return Err(commands::Error::Usage.into()),
            }
        }
        "settings" => settings(&store, iter)?,
        "enqueue" => enqueue(&store, iter)?,
        "retry" | "cancel" | "remove" => {
            let target = id(iter.next())?;
            if iter.next().is_some() {
                return Err(commands::Error::Usage.into());
            }
            act(&store, sub, target)?;
        }
        _ => return Err(commands::Error::Usage.into()),
    }
    Ok(())
}

pub fn completed(root: &Path, output: &Path, package: &str, url: &str) {
    if !matches!(
        run::classify(output),
        run::Kind::Supported(_) | run::Kind::Rar(_)
    ) {
        return;
    }
    let host = url::Url::parse(url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_default();
    let queued = run::block(Store::open(&store_path(root)))
        .map_err(|_| ())
        .and_then(|store| store.map_err(|_| ()))
        .and_then(|store| run::enqueue(&store, output, package, &host).map_err(|_| ()));
    if queued.is_err() {
        eprintln!("extraction: could not queue {}", output.display());
    }
}

pub fn worker(root: &Path, done: &AtomicBool) -> Result<Summary, Error> {
    let stop = || done.load(Ordering::Relaxed);
    while !store_path(root).exists() {
        if stop() {
            return Ok(Summary::default());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    drain(root, &Book::default(), &stop)
}

pub fn report(root: &Path, summary: &Summary) {
    std::thread::scope(|scope| {
        let _ = scope.spawn(|| print_report(root, summary)).join();
    });
}

fn print_report(root: &Path, summary: &Summary) {
    let Ok(Ok(store)) = run::block(Store::open(&store_path(root))) else {
        return;
    };
    for (id, status) in &summary.finished {
        let detail = run::block(store.get(*id))
            .ok()
            .and_then(Result::ok)
            .map_or_else(String::new, |entry| {
                format!("{} ({})", entry.detail, entry.source.display())
            });
        match status {
            Status::Failed | Status::Password => eprintln!("extraction {id} {status}: {detail}"),
            other => println!("extraction {id} {other}: {detail}"),
        }
    }
}
