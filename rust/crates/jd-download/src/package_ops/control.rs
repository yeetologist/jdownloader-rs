use super::{Error, Result};
use crate::{
    catalog::{Catalog, Job, State},
    checkpoint::JobId,
    live_queue::{LiveQueueStore, QueueCommand},
    packages::Packages,
    segments,
    signals::{self, Signal},
};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fs, io, path::Path};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DeleteOptions {
    pub mode: DeleteMode,
    pub confirmed: bool,
    pub confirm_files: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum DeleteMode {
    #[default]
    PackageOnly,
    PackageAndJobs,
    PackageJobsAndFiles,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct PackageControlReport {
    pub packages: usize,
    pub affected_jobs: usize,
    pub signaled_running: usize,
    pub transitioned: usize,
    pub skipped: usize,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct DeleteReport {
    pub packages_removed: usize,
    pub jobs_unbound: usize,
    pub jobs_removed: usize,
    pub files_deleted: usize,
}

pub async fn pause_packages(
    state_root: &Path,
    packages: &Packages,
    catalog: &Catalog,
    live_queue_path: Option<&Path>,
    names: &[String],
) -> Result<PackageControlReport> {
    let member_jobs = resolve_member_jobs(packages, catalog, names).await?;
    let mut report = PackageControlReport {
        packages: names.len(),
        ..PackageControlReport::default()
    };
    let mut to_signal = Vec::new();
    for job in &member_jobs {
        match job.state {
            State::Running => {
                let dir = state_root.join(job.id.0.to_string());
                fs::create_dir_all(&dir)?;
                signals::send(&dir, Signal::Pause)?;
                report.signaled_running += 1;
                report.affected_jobs += 1;
                to_signal.push(job.id);
            }
            State::Queued => {
                if catalog
                    .transition(job.id, State::Queued, State::Paused)
                    .await
                    .is_ok()
                {
                    report.transitioned += 1;
                    report.affected_jobs += 1;
                    to_signal.push(job.id);
                }
            }
            _ => report.skipped += 1,
        }
    }
    if !to_signal.is_empty()
        && let Some(path) = live_queue_path.filter(|p| p.exists())
    {
        let _ = LiveQueueStore::submit(path, &QueueCommand::PauseJobs { jobs: to_signal }).await;
    }
    Ok(report)
}

pub async fn resume_packages(
    state_root: &Path,
    packages: &Packages,
    catalog: &Catalog,
    live_queue_path: Option<&Path>,
    names: &[String],
) -> Result<PackageControlReport> {
    let member_jobs = resolve_member_jobs(packages, catalog, names).await?;
    let mut report = PackageControlReport {
        packages: names.len(),
        ..PackageControlReport::default()
    };
    let mut resumed = Vec::new();
    for job in &member_jobs {
        if job.state == State::Paused {
            let dir = state_root.join(job.id.0.to_string());
            let _ = signals::clear(&dir);
            if catalog
                .transition(job.id, State::Paused, State::Queued)
                .await
                .is_ok()
            {
                report.transitioned += 1;
                report.affected_jobs += 1;
                resumed.push(job.id);
            }
        } else {
            report.skipped += 1;
        }
    }
    if !resumed.is_empty()
        && let Some(path) = live_queue_path.filter(|p| p.exists())
    {
        let _ = LiveQueueStore::submit(path, &QueueCommand::ResumeJobs { jobs: resumed }).await;
    }
    Ok(report)
}

pub async fn retry_packages(
    state_root: &Path,
    packages: &Packages,
    catalog: &Catalog,
    live_queue_path: Option<&Path>,
    names: &[String],
) -> Result<PackageControlReport> {
    let member_jobs = resolve_member_jobs(packages, catalog, names).await?;
    let mut report = PackageControlReport {
        packages: names.len(),
        ..PackageControlReport::default()
    };
    let mut retried = Vec::new();
    let has_waits = state_root.join(crate::waits::FILE).exists();
    let now_ms = crate::waits::now_ms();
    for job in &member_jobs {
        match job.state {
            State::Failed => {
                let dir = state_root.join(job.id.0.to_string());
                let _ = signals::clear(&dir);
                if has_waits {
                    let _ = crate::waits::Waits::update(state_root, |list| {
                        list.clear_eligible_job(job.id.0, now_ms)
                    });
                }
                if catalog
                    .transition(job.id, State::Failed, State::Queued)
                    .await
                    .is_ok()
                {
                    report.transitioned += 1;
                    report.affected_jobs += 1;
                    retried.push(job.id);
                }
            }
            State::Queued => {
                let cleared = has_waits
                    && matches!(
                        crate::waits::Waits::update(state_root, |list| {
                            list.clear_eligible_job(job.id.0, now_ms)
                        }),
                        Ok(crate::waits::ClearJobResult::Cleared)
                    );
                if cleared {
                    report.affected_jobs += 1;
                } else {
                    report.skipped += 1;
                }
            }
            _ => report.skipped += 1,
        }
    }
    if !retried.is_empty()
        && let Some(path) = live_queue_path.filter(|p| p.exists())
    {
        let _ = LiveQueueStore::submit(path, &QueueCommand::RetryFailed { jobs: retried }).await;
    }
    Ok(report)
}

pub async fn cancel_packages(
    state_root: &Path,
    packages: &Packages,
    catalog: &Catalog,
    live_queue_path: Option<&Path>,
    names: &[String],
    confirmed: bool,
) -> Result<PackageControlReport> {
    if !confirmed {
        return Err(Error::ConfirmationRequired);
    }
    let member_jobs = resolve_member_jobs(packages, catalog, names).await?;
    let mut report = PackageControlReport {
        packages: names.len(),
        ..PackageControlReport::default()
    };
    let mut cancelled = Vec::new();
    for job in &member_jobs {
        match job.state {
            State::Running => {
                let dir = state_root.join(job.id.0.to_string());
                fs::create_dir_all(&dir)?;
                signals::send(&dir, Signal::Cancel)?;
                report.signaled_running += 1;
                report.affected_jobs += 1;
                cancelled.push(job.id);
            }
            State::Queued | State::Paused => {
                if catalog
                    .transition(job.id, job.state, State::Cancelled)
                    .await
                    .is_ok()
                {
                    let dir = state_root.join(job.id.0.to_string());
                    let _ = segments::cleanup(&dir);
                    report.transitioned += 1;
                    report.affected_jobs += 1;
                    cancelled.push(job.id);
                }
            }
            _ => report.skipped += 1,
        }
    }
    if !cancelled.is_empty()
        && let Some(path) = live_queue_path.filter(|p| p.exists())
    {
        let _ = LiveQueueStore::submit(path, &QueueCommand::CancelJobs { jobs: cancelled }).await;
    }
    Ok(report)
}

pub async fn delete_packages(
    state_root: &Path,
    packages: &Packages,
    catalog: &Catalog,
    live_queue_path: Option<&Path>,
    names: &[String],
    options: DeleteOptions,
) -> Result<DeleteReport> {
    let DeleteOptions {
        mode,
        confirmed,
        confirm_files,
    } = options;
    if !confirmed {
        return Err(Error::ConfirmationRequired);
    }
    if mode == DeleteMode::PackageJobsAndFiles && !confirm_files {
        return Err(Error::FileDeletionConfirmationRequired);
    }
    let member_jobs = resolve_member_jobs(packages, catalog, names).await?;
    if mode != DeleteMode::PackageOnly
        && let Some(active) = member_jobs.iter().find(|j| j.state == State::Running)
    {
        return Err(Error::ActiveJobRefused(active.id.0));
    }
    let mut report = DeleteReport::default();
    let mut removed_job_ids: Vec<JobId> = Vec::new();
    for job in &member_jobs {
        if packages.unbind(job.id).await.is_ok() {
            report.jobs_unbound += 1;
        }
        if mode != DeleteMode::PackageOnly {
            let removed = catalog.remove_inactive(job.id).await?;
            let dir = state_root.join(job.id.0.to_string());
            let _ = signals::clear(&dir);
            let _ = segments::cleanup(&dir);
            if mode == DeleteMode::PackageJobsAndFiles && remove_regular_file(&removed.output)? {
                report.files_deleted += 1;
            }
            report.jobs_removed += 1;
            removed_job_ids.push(job.id);
        }
    }
    for name in names {
        packages.remove(name).await?;
        report.packages_removed += 1;
    }
    if let Some(path) = live_queue_path.filter(|p| p.exists()) {
        let (store, _guard) = LiveQueueStore::open_exclusive(path).await?;
        for id in removed_job_ids {
            let _ = store.remove_job(id).await;
        }
        for name in names {
            let _ = store.remove_package(name).await;
        }
    }
    Ok(report)
}

async fn resolve_member_jobs(
    packages: &Packages,
    catalog: &Catalog,
    names: &[String],
) -> Result<Vec<Job>> {
    if names.is_empty() {
        return Err(Error::EmptySelection);
    }
    let pkg_list = packages.list().await?;
    let pkg_set: HashSet<&str> = pkg_list.iter().map(|p| p.name.as_str()).collect();
    for name in names {
        if !pkg_set.contains(name.as_str()) {
            return Err(Error::MissingPackage(name.clone()));
        }
    }
    let selected: HashSet<&str> = names.iter().map(String::as_str).collect();
    let assignments = packages.assignments().await?;
    let jobs = catalog.list().await?;
    Ok(jobs
        .into_iter()
        .filter(|job| {
            assignments
                .get(&job.id)
                .is_some_and(|pkg| selected.contains(pkg.name.as_str()))
        })
        .collect())
}

fn remove_regular_file(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_file() => Ok(false),
        Ok(_) => {
            fs::remove_file(path)?;
            Ok(true)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
