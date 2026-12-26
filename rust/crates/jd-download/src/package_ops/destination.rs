use super::{Error, Result};
use crate::{
    catalog::{Catalog, Job, State},
    checkpoint::JobId,
    live_queue::{LiveQueueStore, QueueCommand},
    packages::{Package, Packages},
    signals::{self, Signal},
    space,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DestinationOptions {
    pub policy: DestinationPolicy,
    pub pause_timeout: Duration,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum DestinationPolicy {
    #[default]
    PendingOnly,
    MigratePaused,
    SafePauseAndMigrate,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum DestinationDisposition {
    MovePending,
    MigratePaused { partial_bytes: u64 },
    PauseAndMigrateActive { partial_bytes: u64 },
    SkipActiveRunning { reason: String },
    SkipPausedPartial { reason: String },
    SkipTerminal { state: String },
    Conflict { reason: String },
    Unchanged,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DestinationPlanEntry {
    pub package: String,
    pub job_id: u64,
    pub state: String,
    pub old_output: PathBuf,
    pub new_output: PathBuf,
    pub disposition: DestinationDisposition,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DestinationPlan {
    pub target_folder: PathBuf,
    pub policy: DestinationPolicy,
    pub packages: Vec<String>,
    pub entries: Vec<DestinationPlanEntry>,
    pub conflicts: usize,
    pub movable: usize,
    pub skipped_active: usize,
    pub skipped_paused: usize,
    pub skipped_terminal: usize,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DestinationApplyReport {
    pub target_folder: PathBuf,
    pub packages_updated: usize,
    pub pending_moved: usize,
    pub partials_migrated: usize,
    pub paused_active: usize,
    pub skipped_active: usize,
    pub skipped_paused: usize,
    pub skipped_terminal: usize,
}

pub async fn preview_destination(
    state_root: &Path,
    packages: &Packages,
    catalog: &Catalog,
    package_names: &[String],
    new_folder: &Path,
    policy: DestinationPolicy,
) -> Result<DestinationPlan> {
    if package_names.is_empty() {
        return Err(Error::EmptySelection);
    }
    let target_folder = validate_target_dir(state_root, new_folder)?;
    let pkg_list = packages.list().await?;
    let pkg_set: HashSet<&str> = pkg_list.iter().map(|p| p.name.as_str()).collect();
    for name in package_names {
        if !pkg_set.contains(name.as_str()) {
            return Err(Error::MissingPackage(name.clone()));
        }
    }
    let selected: HashSet<&str> = package_names.iter().map(String::as_str).collect();
    let assignments = packages.assignments().await?;
    let jobs = catalog.list().await?;
    let mut selected_jobs: Vec<(String, Job)> = Vec::new();
    let mut other_outputs: HashSet<PathBuf> = HashSet::new();
    for job in jobs {
        if let Some(pkg) = assignments.get(&job.id)
            && selected.contains(pkg.name.as_str())
        {
            selected_jobs.push((pkg.name.clone(), job));
        } else {
            other_outputs.insert(job.output);
        }
    }
    let mut seen_targets: HashSet<PathBuf> = HashSet::new();
    let mut entries = Vec::with_capacity(selected_jobs.len());
    let mut conflicts = 0usize;
    let mut movable = 0usize;
    let mut skipped_active = 0usize;
    let mut skipped_paused = 0usize;
    let mut skipped_terminal = 0usize;
    for (pkg_name, job) in selected_jobs {
        let entry = classify_job(
            state_root,
            &target_folder,
            policy,
            &pkg_name,
            &job,
            &other_outputs,
            &mut seen_targets,
        )?;
        match &entry.disposition {
            DestinationDisposition::MovePending
            | DestinationDisposition::MigratePaused { .. }
            | DestinationDisposition::PauseAndMigrateActive { .. } => movable += 1,
            DestinationDisposition::SkipActiveRunning { .. } => skipped_active += 1,
            DestinationDisposition::SkipPausedPartial { .. } => skipped_paused += 1,
            DestinationDisposition::SkipTerminal { .. } => skipped_terminal += 1,
            DestinationDisposition::Conflict { .. } => conflicts += 1,
            DestinationDisposition::Unchanged => (),
        }
        entries.push(entry);
    }
    Ok(DestinationPlan {
        target_folder,
        policy,
        packages: package_names.to_vec(),
        entries,
        conflicts,
        movable,
        skipped_active,
        skipped_paused,
        skipped_terminal,
    })
}

pub async fn apply_destination(
    state_root: &Path,
    packages: &Packages,
    catalog: &Catalog,
    live_queue_path: Option<&Path>,
    package_names: &[String],
    new_folder: &Path,
    options: DestinationOptions,
) -> Result<DestinationApplyReport> {
    let plan = preview_destination(
        state_root,
        packages,
        catalog,
        package_names,
        new_folder,
        options.policy,
    )
    .await?;
    if let Some(conflict) = plan.entries.iter().find_map(|e| match &e.disposition {
        DestinationDisposition::Conflict { reason } => Some(reason.clone()),
        _ => None,
    }) {
        return Err(Error::DestinationConflict(conflict));
    }
    let active_to_pause: Vec<JobId> = plan
        .entries
        .iter()
        .filter(|e| {
            matches!(
                e.disposition,
                DestinationDisposition::PauseAndMigrateActive { .. }
            )
        })
        .map(|e| JobId(e.job_id))
        .collect();
    if !active_to_pause.is_empty() {
        cooperatively_pause_and_wait(
            state_root,
            catalog,
            live_queue_path,
            &active_to_pause,
            options.pause_timeout,
        )
        .await?;
    }
    let total_partial_bytes: u64 = plan
        .entries
        .iter()
        .filter_map(|e| match e.disposition {
            DestinationDisposition::MigratePaused { partial_bytes }
            | DestinationDisposition::PauseAndMigrateActive { partial_bytes } => {
                Some(partial_bytes)
            }
            _ => None,
        })
        .fold(0u64, u64::saturating_add);
    let _held = if total_partial_bytes > 0 {
        let probe_dir = nearest_existing_dir(&plan.target_folder)?;
        Some(
            space::reserve_all(&[(probe_dir.as_path(), total_partial_bytes)])
                .map_err(|e| Error::InsufficientSpace(e.to_string()))?,
        )
    } else {
        None
    };
    fs::create_dir_all(&plan.target_folder)?;
    let (packages_updated, pending_moved, partials_migrated) =
        commit_destination_plan(state_root, packages, catalog, &plan).await?;
    Ok(DestinationApplyReport {
        target_folder: plan.target_folder,
        packages_updated,
        pending_moved,
        partials_migrated,
        paused_active: active_to_pause.len(),
        skipped_active: plan.skipped_active,
        skipped_paused: plan.skipped_paused,
        skipped_terminal: plan.skipped_terminal,
    })
}

async fn commit_destination_plan(
    state_root: &Path,
    packages: &Packages,
    catalog: &Catalog,
    plan: &DestinationPlan,
) -> Result<(usize, usize, usize)> {
    let pkg_list = packages.list().await?;
    let pkg_map: HashMap<String, Package> =
        pkg_list.into_iter().map(|p| (p.name.clone(), p)).collect();
    let mut packages_updated = 0usize;
    for name in &plan.packages {
        let Some(mut pkg) = pkg_map.get(name).cloned() else {
            return Err(Error::MissingPackage(name.clone()));
        };
        pkg.folder = plan.target_folder.clone();
        packages.edit(name, &pkg).await?;
        packages_updated += 1;
    }
    let mut pending_moved = 0usize;
    let mut partials_migrated = 0usize;
    for entry in &plan.entries {
        match entry.disposition {
            DestinationDisposition::MovePending => {
                catalog
                    .update_output(JobId(entry.job_id), &entry.new_output)
                    .await?;
                pending_moved += 1;
            }
            DestinationDisposition::MigratePaused { .. }
            | DestinationDisposition::PauseAndMigrateActive { .. } => {
                let job_dir = state_root.join(entry.job_id.to_string());
                let _ = validate_partial_dir(&job_dir)?;
                catalog
                    .update_output(JobId(entry.job_id), &entry.new_output)
                    .await?;
                partials_migrated += 1;
            }
            _ => (),
        }
    }
    Ok((packages_updated, pending_moved, partials_migrated))
}

fn classify_job(
    state_root: &Path,
    target_folder: &Path,
    policy: DestinationPolicy,
    pkg_name: &str,
    job: &Job,
    other_outputs: &HashSet<PathBuf>,
    seen_targets: &mut HashSet<PathBuf>,
) -> Result<DestinationPlanEntry> {
    let file_name = job.output.file_name().ok_or(Error::InvalidFolder)?;
    let new_output = target_folder.join(file_name);
    let state = format!("{:?}", job.state);
    if new_output == job.output {
        return Ok(DestinationPlanEntry {
            package: pkg_name.to_owned(),
            job_id: job.id.0,
            state,
            old_output: job.output.clone(),
            new_output,
            disposition: DestinationDisposition::Unchanged,
        });
    }
    let disposition = match job.state {
        State::Completed | State::Failed | State::Cancelled => {
            DestinationDisposition::SkipTerminal {
                state: state.clone(),
            }
        }
        State::Running => match policy {
            DestinationPolicy::PendingOnly | DestinationPolicy::MigratePaused => {
                DestinationDisposition::SkipActiveRunning {
                    reason: "running transfer requires explicit safe pause and migration"
                        .to_owned(),
                }
            }
            DestinationPolicy::SafePauseAndMigrate => {
                if let Some(reason) = check_collision(&new_output, other_outputs, seen_targets) {
                    DestinationDisposition::Conflict { reason }
                } else {
                    let partial_bytes =
                        validate_partial_dir(&state_root.join(job.id.0.to_string()))?;
                    DestinationDisposition::PauseAndMigrateActive { partial_bytes }
                }
            }
        },
        State::Paused => match policy {
            DestinationPolicy::PendingOnly => DestinationDisposition::SkipPausedPartial {
                reason: "paused job skipped under pending-only destination policy".to_owned(),
            },
            DestinationPolicy::MigratePaused | DestinationPolicy::SafePauseAndMigrate => {
                if let Some(reason) = check_collision(&new_output, other_outputs, seen_targets) {
                    DestinationDisposition::Conflict { reason }
                } else {
                    let partial_bytes =
                        validate_partial_dir(&state_root.join(job.id.0.to_string()))?;
                    DestinationDisposition::MigratePaused { partial_bytes }
                }
            }
        },
        State::Queued => {
            if let Some(reason) = check_collision(&new_output, other_outputs, seen_targets) {
                DestinationDisposition::Conflict { reason }
            } else {
                DestinationDisposition::MovePending
            }
        }
    };
    Ok(DestinationPlanEntry {
        package: pkg_name.to_owned(),
        job_id: job.id.0,
        state,
        old_output: job.output.clone(),
        new_output,
        disposition,
    })
}

fn check_collision(
    new_output: &Path,
    other_outputs: &HashSet<PathBuf>,
    seen_targets: &mut HashSet<PathBuf>,
) -> Option<String> {
    if !seen_targets.insert(new_output.to_path_buf()) {
        return Some(format!(
            "duplicate destination in batch: {}",
            new_output.display()
        ));
    }
    if other_outputs.contains(new_output) {
        return Some(format!(
            "another queued job already targets {}",
            new_output.display()
        ));
    }
    match fs::symlink_metadata(new_output) {
        Ok(_) => Some(format!(
            "destination already exists on disk: {}",
            new_output.display()
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => Some(format!("cannot inspect destination: {}", e.kind())),
    }
}

async fn cooperatively_pause_and_wait(
    state_root: &Path,
    catalog: &Catalog,
    live_queue_path: Option<&Path>,
    jobs: &[JobId],
    timeout: Duration,
) -> Result<()> {
    for id in jobs {
        let dir = state_root.join(id.0.to_string());
        fs::create_dir_all(&dir)?;
        signals::send(&dir, Signal::Pause)?;
    }
    if let Some(path) = live_queue_path.filter(|p| p.exists()) {
        let _ = LiveQueueStore::submit(
            path,
            &QueueCommand::PauseJobs {
                jobs: jobs.to_vec(),
            },
        )
        .await;
    }
    let deadline = Instant::now() + timeout;
    loop {
        let current = catalog.list().await?;
        let states: HashMap<JobId, State> = current.into_iter().map(|j| (j.id, j.state)).collect();
        let mut pending = None;
        for id in jobs {
            match states.get(id).copied() {
                Some(State::Paused) => (),
                Some(State::Running) => {
                    pending = Some(*id);
                    break;
                }
                _ => return Err(Error::ActiveJobRefused(id.0)),
            }
        }
        let Some(still_running) = pending else {
            return Ok(());
        };
        if Instant::now() >= deadline {
            return Err(Error::PauseTimeout(still_running.0));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn validate_target_dir(state_root: &Path, folder: &Path) -> Result<PathBuf> {
    let raw = folder.to_str().ok_or(Error::InvalidFolder)?;
    if raw.is_empty()
        || !folder.is_absolute()
        || raw.chars().any(char::is_control)
        || folder.components().any(|c| c == Component::ParentDir)
    {
        return Err(Error::InvalidFolder);
    }
    if folder.starts_with(state_root) {
        return Err(Error::InsideStateRoot);
    }
    if let Ok(canon_root) = fs::canonicalize(state_root)
        && let Ok(canon_folder) = fs::canonicalize(folder)
        && canon_folder.starts_with(&canon_root)
    {
        return Err(Error::InsideStateRoot);
    }
    match fs::symlink_metadata(folder) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => Err(Error::InvalidFolder),
        Ok(_) => Ok(folder.to_path_buf()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(folder.to_path_buf()),
        Err(e) => Err(e.into()),
    }
}

fn validate_partial_dir(dir: &Path) -> Result<u64> {
    match fs::symlink_metadata(dir) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => {
            return Err(Error::UnsafePartial(format!(
                "job partial directory is not a regular directory: {}",
                dir.display()
            )));
        }
        Ok(_) => (),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e.into()),
    }
    let mut total = 0u64;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let meta = fs::symlink_metadata(entry.path())?;
        if meta.file_type().is_symlink() {
            return Err(Error::UnsafePartial(format!(
                "symlink found in partial directory: {}",
                entry.path().display()
            )));
        }
        if meta.is_file() {
            total = total.saturating_add(meta.len());
        }
    }
    Ok(total)
}

fn nearest_existing_dir(path: &Path) -> Result<PathBuf> {
    let mut cursor = path;
    loop {
        if cursor.exists() {
            return Ok(cursor.to_path_buf());
        }
        cursor = cursor.parent().ok_or(Error::InvalidFolder)?;
    }
}
