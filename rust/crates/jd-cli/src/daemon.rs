use crate::{
    Error, commands, queued,
    session::{self, Session},
};
use jd_download::{
    catalog::Catalog,
    live_queue::{
        ApplyReport, GlobalControl, GlobalMode, LiveQueueStore, QueueCoordinator, StopMark,
    },
    packages::Packages,
};
use std::{
    fs::{File, TryLockError},
    io::{self, Read},
    path::Path,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant, SystemTime},
};

fn open(path: &Path) -> io::Result<File> {
    match path.symlink_metadata() {
        Ok(meta) if !meta.is_file() => return Err(io::ErrorKind::InvalidInput.into()),
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => (),
    }
    File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
}

fn control(root: &Path) -> io::Result<File> {
    let file = open(&root.join("daemon.control"))?;
    file.lock()?;
    Ok(file)
}

fn claim(root: &Path) -> io::Result<Option<File>> {
    let file = open(&root.join("daemon.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

pub fn status(root: &Path, stop: bool) -> io::Result<()> {
    let control = control(root)?;
    if claim(root)?.is_some() {
        println!("stopped");
    } else if control.metadata()?.len() != 0 {
        println!("stopping");
    } else if stop {
        control.set_len(1)?;
        println!("stopping");
    } else {
        println!("running");
    }
    Ok(())
}

fn stamp(path: &Path) -> io::Result<Option<(SystemTime, u64)>> {
    match path.symlink_metadata() {
        Ok(meta) => Ok(Some((meta.modified()?, meta.len()))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub async fn drain_live_commands(
    root: &Path,
    global: &mut GlobalControl,
) -> Result<(ApplyReport, StopMark), Error> {
    let (store, _live_lock) = LiveQueueStore::open_exclusive(&root.join("live_queue.db"))
        .await
        .map_err(|err| Error::from(io::Error::other(err.to_string())))?;
    let catalog = Catalog::open(&root.join("catalog.db"))
        .await
        .map_err(|err| Error::from(io::Error::other(err.to_string())))?;
    let packages = Packages::open(&root.join("packages.db"))
        .await
        .map_err(|err| Error::from(io::Error::other(err.to_string())))?;
    crate::schedule_watch::release_on_start(root, &store).await?;
    crate::activation::register(&store, &catalog, &packages).await?;
    let mut coordinator = QueueCoordinator::new(root, &catalog, &packages, &store, global);
    let report = coordinator
        .drain_pending(64)
        .await
        .map_err(|err| Error::from(io::Error::other(err.to_string())))?;
    let stop_mark = store
        .stop_mark()
        .await
        .map_err(|err| Error::from(io::Error::other(err.to_string())))?;
    if stop_mark == StopMark::Hidden {
        store
            .set_stop_mark(&StopMark::None)
            .await
            .map_err(|err| Error::from(io::Error::other(err.to_string())))?;
        global.finish_stop();
    }
    Ok((report, stop_mark))
}

fn restore(root: &Path, shared: &Mutex<GlobalControl>) -> Result<Session, Error> {
    let mut global = shared.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(saved) = session::load(root)? {
        global.speed = saved.speed;
        if saved.paused {
            jd_download::throttle::set(
                root,
                None,
                saved.speed.effective_limit(GlobalMode::Running),
            )?;
        }
    }
    let current = Session::of(&global);
    session::save(root, current)?;
    Ok(current)
}

pub async fn run(root: &Path, auto: bool) -> Result<(), Error> {
    defaults(root)?;
    let control = control(root)?;
    let Some(_instance) = claim(root)? else {
        if auto {
            println!("running");
            return Ok(());
        }
        return Err(Error::DaemonRunning);
    };
    if auto && !session::load(root)?.is_some_and(|s| s.running) {
        println!("stopped");
        return Ok(());
    }
    control.set_len(0)?;
    control.unlock()?;
    let boot_id = format!(
        "boot-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    );
    let mut previous = None;
    let mut checked = Instant::now();
    let mut wake: Option<Instant> = None;
    let shared = Arc::new(Mutex::new(GlobalControl {
        mode: GlobalMode::Running,
        ..GlobalControl::default()
    }));
    let mut saved = restore(root, &shared)?;
    while control.metadata()?.len() == 0 {
        let step = crate::schedule_watch::step(root, &jd_download::schedule::SystemClock, &boot_id)
            .await?;
        let mut stop_blocked = false;
        let mut global = *shared.lock().unwrap_or_else(PoisonError::into_inner);
        if stamp(&root.join("live_queue.db"))?.is_some() {
            let (report, stop_mark) = drain_live_commands(root, &mut global).await?;
            *shared.lock().unwrap_or_else(PoisonError::into_inner) = global;
            if report.applied > 0 {
                previous = None;
            }
            if matches!(stop_mark, StopMark::Hidden) {
                stop_blocked = true;
            }
        }
        let dispatch_allowed = matches!(global.mode, GlobalMode::Running | GlobalMode::Paused)
            && !stop_blocked
            && !step.queue_paused;
        let revision = (
            stamp(&root.join("catalog.db"))?,
            stamp(&root.join("catalog.db-wal"))?,
            stamp(&root.join("mirrors.db"))?,
            stamp(&root.join("mirrors.db-wal"))?,
            stamp(&root.join(jd_download::waits::FILE))?,
            stamp(&root.join(jd_download::conflicts::FILE))?,
            stamp(&root.join(jd_download::conflicts::POLICY_FILE))?,
            stamp(&root.join(jd_download::attention::FILE))?,
        );
        if dispatch_allowed
            && (revision.0.is_some() || revision.2.is_some())
            && (step.start_requested
                || previous != Some(revision)
                || wake.is_some_and(|at| Instant::now() >= at)
                || checked.elapsed() >= Duration::from_secs(30))
        {
            let mut command = defaults(root)?;
            if let commands::Command::Start { defer, .. } = &mut command {
                *defer = true;
            }
            match queued::locked_with(root, command, Some(Arc::clone(&shared))).await {
                Ok(()) | Err(Error::Failed) => {
                    previous = Some(revision);
                    checked = Instant::now();
                    wake = crate::engine::next_due(root)?.map(|due| checked + due);
                }
                Err(Error::QueueBusy) => (),
                Err(error) => return Err(error),
            }
        }
        let current = Session::of(&shared.lock().unwrap_or_else(PoisonError::into_inner));
        if current != saved {
            session::save(root, current)?;
            saved = current;
        }
        if control.metadata()?.len() == 0 {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }
    session::save(root, saved.closed())
}

#[derive(serde::Deserialize)]
struct Settings {
    version: u8,
    jobs: u16,
    per_host: u16,
    #[serde(default)]
    per_host_enabled: bool,
    connections: u16,
    #[serde(default)]
    extract: bool,
    network: Option<[u32; 4]>,
}

fn defaults(root: &Path) -> Result<commands::Command, Error> {
    const MAX: u64 = 32 * 1024;
    let path = root.join("desktop-settings.json");
    match path.symlink_metadata() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(commands::start(&mut std::iter::empty())?);
        }
        Err(error) => return Err(error.into()),
        Ok(meta) if !meta.is_file() || meta.len() > MAX => return Err(Error::DaemonSettings),
        Ok(_) => (),
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(MAX + 1).read_to_end(&mut bytes)?;
    let saved: Settings = serde_json::from_slice(&bytes).map_err(|_| Error::DaemonSettings)?;
    if !matches!(saved.version, 1..=4) || bytes.len() as u64 > MAX {
        return Err(Error::DaemonSettings);
    }
    let limited = if saved.version < 4 {
        saved.per_host != 1
    } else {
        saved.per_host_enabled
    };
    let mut args = vec!["--jobs".into(), saved.jobs.to_string()];
    if limited {
        args.extend(["--per-host".into(), saved.per_host.to_string()]);
    }
    args.extend(["--connections".into(), saved.connections.to_string()]);
    if let Some(network) = saved.network {
        for (name, value) in [
            "--connect-timeout",
            "--stall-timeout",
            "--retries",
            "--retry-window",
        ]
        .into_iter()
        .zip(network)
        {
            args.extend([name.into(), value.to_string()]);
        }
    }
    if saved.extract {
        args.push("--extract".into());
    }
    commands::start(&mut args.into_iter().map(Into::into)).map_err(|_| Error::DaemonSettings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use commands::Command::Start;
    use std::fs;

    #[test]
    fn reloads_valid_limits_and_rejects_invalid_snapshots() -> Result<(), Error> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let path = root.join("desktop-settings.json");
        assert!(matches!(
            defaults(root)?,
            Start {
                jobs: 3,
                extract: false,
                ..
            }
        ));
        let valid =
            r#"{"version":1,"jobs":5,"per_host":2,"connections":4,"extract":true,"light":false}"#;
        fs::write(&path, valid.replace(":1", ":2"))?;
        assert!(matches!(
            defaults(root)?,
            Start {
                jobs: 5,
                extract: true,
                ..
            }
        ));
        fs::write(
            &path,
            valid
                .replace(":1", ":3")
                .replace('{', "{\"network\":[15,45,4,90],"),
        )?;
        assert!(
            matches!(defaults(root)?,Start {timeouts,retry,..} if timeouts.stall.as_secs()==45 && retry.max_attempts==4)
        );
        fs::write(&path, valid)?;
        assert!(matches!(
            defaults(root)?,
            Start {
                jobs: 5,
                per_host: 2,
                connections: 4,
                extract: true,
                ..
            }
        ));
        fs::write(
            &path,
            r#"{"version":4,"jobs":5,"per_host":2,"per_host_enabled":false,"connections":4}"#,
        )?;
        assert!(matches!(
            defaults(root)?,
            Start {
                jobs: 5,
                per_host: 5,
                ..
            }
        ));
        fs::write(
            &path,
            r#"{"version":3,"jobs":5,"per_host":1,"connections":4}"#,
        )?;
        assert!(matches!(defaults(root)?, Start { per_host: 5, .. }));
        for invalid in [
            valid.replace(":5", ":256"),
            valid.replace(":1", ":99"),
            "{".into(),
            " ".repeat(32769),
        ] {
            fs::write(&path, invalid)?;
            assert!(matches!(defaults(root), Err(Error::DaemonSettings)));
        }
        Ok(())
    }
}
