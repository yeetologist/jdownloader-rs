use crate::Error;
use jd_download::{
    catalog::{self, Catalog, State},
    checkpoint::JobId,
    monitor::Monitor,
    packages::{self, Packages},
    segments,
};
use std::{fs, io, path::Path};

pub async fn list(catalog: &Catalog) -> Result<(), Error> {
    for entry in catalog.history().await? {
        println!(
            "{} {:?} {}",
            entry.id.0,
            entry.state,
            entry.output.display()
        );
    }
    Ok(())
}

pub async fn forget(root: &Path, catalog: &Catalog, id: JobId) -> Result<(), Error> {
    let jobs = catalog.list().await?;
    let job = jobs
        .iter()
        .find(|job| job.id == id)
        .ok_or(catalog::Error::Stale)?;
    if !matches!(job.state, State::Completed | State::Cancelled) {
        return Err(catalog::Error::InvalidTransition.into());
    }
    let dir = root.join(id.0.to_string());
    if jobs.iter().any(|job| job.output.starts_with(&dir)) {
        return Err(Error::Path);
    }
    let monitor = Monitor::open(root)?;
    let packages = Packages::open(&root.join("packages.db")).await?;
    cleanup(&dir)?;
    match packages.unbind(id).await {
        Ok(()) | Err(packages::Error::MissingBinding) => (),
        Err(e) => return Err(e.into()),
    }
    monitor.remove(id)?;
    catalog.forget(id).await?;
    if let Ok(store) = jd_download::insights::history::HistoryStore::open(root).await {
        let _ = store.forget_job(id.0).await;
    }
    println!("{} Forgotten", id.0);
    Ok(())
}

fn directory(path: &Path) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_dir() => Ok(true),
        Ok(_) => Err(io::ErrorKind::InvalidData.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn remove_files(dir: &Path, names: &[&str]) -> io::Result<()> {
    for name in names {
        let path = dir.join(name);
        let meta = match path.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            other => other?,
        };
        if !meta.is_file() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        #[cfg(unix)]
        if std::os::unix::fs::MetadataExt::nlink(&meta) != 1 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        fs::remove_file(path)?;
    }
    match fs::remove_dir(dir) {
        Err(e) if e.kind() == io::ErrorKind::DirectoryNotEmpty => Ok(()),
        result => result,
    }
}

fn cleanup(dir: &Path) -> io::Result<()> {
    if !directory(dir)? {
        return Ok(());
    }
    let range = dir.join("range");
    if directory(&range)? {
        remove_files(
            &range,
            &[
                "payload.part",
                "binding",
                "checkpoint.db",
                "checkpoint.db-wal",
                "checkpoint.db-tshm",
            ],
        )?;
    }
    if let Err(e) = segments::cleanup(dir)
        && e.kind() != io::ErrorKind::DirectoryNotEmpty
    {
        return Err(e);
    }
    remove_files(
        dir,
        &[
            "sequential.part",
            "sequential.checkpoint",
            "completion.proof",
        ],
    )
}
