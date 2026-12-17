use crate::{Error, commands, queued};
use std::{
    fs::{File, TryLockError},
    io,
    path::Path,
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

pub async fn run(root: &Path) -> Result<(), Error> {
    let control = control(root)?;
    let _instance = claim(root)?.ok_or(Error::DaemonRunning)?;
    control.set_len(0)?;
    control.unlock()?;
    let mut previous = None;
    let mut checked = Instant::now();
    while control.metadata()?.len() == 0 {
        if let Some(db) = stamp(&root.join("catalog.db"))? {
            let revision = (db, stamp(&root.join("catalog.db-wal"))?);
            if previous != Some(revision) || checked.elapsed() >= Duration::from_secs(30) {
                let command = commands::start(&mut std::iter::empty())?;
                match queued::locked(root, command).await {
                    Ok(()) | Err(Error::Failed) => {
                        previous = Some(revision);
                        checked = Instant::now();
                    }
                    Err(Error::QueueBusy) => (),
                    Err(error) => return Err(error),
                }
            }
        }
        if control.metadata()?.len() == 0 {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }
    Ok(())
}
