use super::{
    Error, ForceConstraints, GlobalControl, LimitsPatch, LiveQueueStore, QueueCommand, Result,
    RuntimeStatus, StopMark, StoredCommand,
};
use crate::{
    catalog::{Catalog, Job, State},
    checkpoint::JobId,
    packages::{Package, Packages},
    signals::{self, Signal},
    throttle,
};
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Debug, Default)]
pub struct ApplyReport {
    pub applied: usize,
    pub rejected: usize,
    pub forced_queue: Vec<JobId>,
}

pub struct QueueCoordinator<'a> {
    pub root: &'a Path,
    pub catalog: &'a Catalog,
    pub packages: &'a Packages,
    pub store: &'a LiveQueueStore,
    pub control: &'a mut GlobalControl,
    pub forced_queue: Vec<JobId>,
    pub active_jobs: HashSet<JobId>,
    pub cooldown_jobs: HashSet<JobId>,
    pub blocked_providers: HashSet<JobId>,
    pub flagged_jobs: HashSet<JobId>,
    pub integrity_failed: HashSet<JobId>,
    pub disk_available: bool,
    pub max_normal: usize,
    pub max_forced: usize,
}

impl<'a> QueueCoordinator<'a> {
    pub fn new(
        root: &'a Path,
        catalog: &'a Catalog,
        packages: &'a Packages,
        store: &'a LiveQueueStore,
        control: &'a mut GlobalControl,
    ) -> Self {
        Self {
            root,
            catalog,
            packages,
            store,
            control,
            forced_queue: Vec::new(),
            active_jobs: HashSet::new(),
            cooldown_jobs: HashSet::new(),
            blocked_providers: HashSet::new(),
            flagged_jobs: HashSet::new(),
            integrity_failed: HashSet::new(),
            disk_available: true,
            max_normal: usize::from(super::DEFAULT_MAX_DOWNLOADS),
            max_forced: usize::from(super::DEFAULT_MAX_FORCED_DOWNLOADS),
        }
    }

    pub async fn drain_pending(&mut self, limit: usize) -> Result<ApplyReport> {
        let pending = self.store.pending_commands(limit).await?;
        let mut report = ApplyReport::default();
        for item in pending {
            match self.apply_stored(&item).await {
                Ok(payload) => {
                    self.store
                        .mark_command_applied(item.seq, item.command.kind_name(), &payload)
                        .await?;
                    report.applied += 1;
                }
                Err(err) => {
                    self.store
                        .mark_command_rejected(item.seq, &err.to_string())
                        .await?;
                    report.rejected += 1;
                }
            }
        }
        report.forced_queue.clone_from(&self.forced_queue);
        Ok(report)
    }

    async fn apply_stored(&mut self, stored: &StoredCommand) -> Result<String> {
        match &stored.command {
            QueueCommand::GlobalStart => self.apply_global_start(),
            QueueCommand::GlobalPause => self.apply_global_pause(),
            QueueCommand::GlobalResume => self.apply_global_resume(),
            QueueCommand::GlobalGracefulStop => {
                self.control.request_graceful_stop();
                Ok("graceful_stop".to_owned())
            }
            QueueCommand::GlobalSafeStop => self.apply_safe_stop().await,
            QueueCommand::ForceStart { jobs } => self.apply_force_start(jobs).await,
            QueueCommand::RetryFailed { jobs } => self.apply_retry(jobs).await,
            QueueCommand::ResetJobs { jobs, confirmed } => self.apply_reset(jobs, *confirmed).await,
            QueueCommand::PauseJobs { jobs } => self.apply_pause_jobs(jobs).await,
            QueueCommand::ResumeJobs { jobs } => self.apply_resume_jobs(jobs).await,
            QueueCommand::CancelJobs { jobs } => self.apply_cancel_jobs(jobs).await,
            QueueCommand::ForgetJobs { jobs } => self.apply_forget_jobs(jobs).await,
            QueueCommand::DeleteJobs { jobs, confirmed } => {
                self.apply_delete_jobs(jobs, *confirmed).await
            }
            QueueCommand::SetPriority { jobs, priority } => {
                self.store.set_job_priority(jobs, *priority).await?;
                Ok(format!("priority:{}", priority.as_signed()))
            }
            QueueCommand::SetPackagePriority { package, priority } => {
                self.apply_package_priority(package, *priority).await
            }
            QueueCommand::SetEnabled { jobs, enabled } => {
                self.store.set_job_enabled(jobs, *enabled).await?;
                Ok(format!("enabled:{enabled}"))
            }
            QueueCommand::SetSkipped { jobs, skipped } => {
                self.store.set_job_skipped(jobs, *skipped).await?;
                Ok(format!("skipped:{skipped}"))
            }
            QueueCommand::MoveJobs { jobs, op } => {
                self.store.move_jobs(jobs, op).await?;
                Ok("moved_jobs".to_owned())
            }
            QueueCommand::MovePackages { packages, op } => {
                self.store.move_packages(packages, op).await?;
                Ok("moved_packages".to_owned())
            }
            QueueCommand::MoveJobsToPackage { jobs, target } => {
                self.apply_move_jobs_to_package(jobs, target).await
            }
            QueueCommand::MergePackages { sources, target } => {
                self.apply_merge_packages(sources, target).await
            }
            QueueCommand::SplitPackage {
                source,
                jobs,
                new_package,
            } => self.apply_split_package(source, jobs, new_package).await,
            QueueCommand::EditWaitingJob {
                job,
                new_name,
                new_dir,
            } => {
                self.apply_edit_waiting(*job, new_name.as_deref(), new_dir.as_deref())
                    .await
            }
            QueueCommand::SetStopMark { input } => self.apply_stop_mark(input.clone(), false).await,
            QueueCommand::ToggleStopMark { input } => {
                self.apply_stop_mark(input.clone(), true).await
            }
            QueueCommand::SetLimits { patch } => self.apply_limits(patch),
            QueueCommand::AddLiveJob {
                url,
                output,
                package,
                priority,
            } => {
                self.apply_add_live_job(url, output, package, *priority)
                    .await
            }
        }
    }

    fn sync_throttle(&self) -> Result<()> {
        throttle::set(self.root, None, self.control.effective_speed_limit())?;
        Ok(())
    }

    fn apply_global_start(&mut self) -> Result<String> {
        self.control.start(false);
        self.sync_throttle()?;
        Ok(format!(
            "running:limit={}",
            self.control.effective_speed_limit()
        ))
    }

    fn apply_global_pause(&mut self) -> Result<String> {
        let changed = self.control.pause();
        self.sync_throttle()?;
        Ok(format!(
            "paused:{changed}:limit={}",
            self.control.effective_speed_limit()
        ))
    }

    fn apply_global_resume(&mut self) -> Result<String> {
        let changed = self.control.resume();
        self.sync_throttle()?;
        Ok(format!(
            "resumed:{changed}:limit={}",
            self.control.effective_speed_limit()
        ))
    }

    async fn apply_safe_stop(&mut self) -> Result<String> {
        self.control.request_safe_stop();
        let jobs = self.catalog.list().await?;
        for job in jobs {
            if job.state == State::Running || self.active_jobs.contains(&job.id) {
                let dir = job_dir(self.root, job.id);
                if dir.is_dir() {
                    let _ = signals::send(&dir, Signal::Pause);
                }
            }
        }
        Ok("safe_stop".to_owned())
    }

    async fn apply_force_start(&mut self, jobs: &[JobId]) -> Result<String> {
        if jobs.is_empty() {
            return Err(Error::Missing);
        }
        let catalog_map = self.catalog_map().await?;
        let order_map = self.order_map().await?;
        let waits_index = self
            .root
            .join(crate::waits::FILE)
            .exists()
            .then(|| crate::waits::Waits::load(self.root).ok())
            .flatten()
            .map(|w| crate::waits::Index::new(&w));
        let now_ms = crate::waits::now_ms();
        let mut accepted = Vec::new();
        for job_id in jobs {
            let job = catalog_map.get(job_id).ok_or(Error::Missing)?;
            let enabled = order_map.get(job_id).is_none_or(|entry| entry.enabled);
            let status =
                runtime_status_for(job.state, enabled, false, self.active_jobs.contains(job_id));
            let host = url::Url::parse(&job.url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_owned))
                .unwrap_or_default();
            let wait_blocked = waits_index
                .as_ref()
                .and_then(|idx| idx.blocking(job_id.0, &host, now_ms))
                .is_some_and(|w| {
                    matches!(w.scope, crate::waits::Scope::Host(_))
                        || w.binding_server_deadline(now_ms).is_some()
                });
            let gate = |ok: bool| {
                if ok {
                    super::Gate::Allowed
                } else {
                    super::Gate::Blocked
                }
            };
            let constraints = ForceConstraints {
                enabled,
                provider: gate(!self.blocked_providers.contains(job_id)),
                disk: gate(self.disk_available),
                integrity: gate(!self.integrity_failed.contains(job_id)),
                safety: gate(!self.flagged_jobs.contains(job_id)),
                cooldown: gate(!self.cooldown_jobs.contains(job_id) && !wait_blocked),
                status,
            };
            constraints.check().map_err(Error::ForceBlocked)?;
            accepted.push(*job_id);
        }
        if self.control.mode == super::GlobalMode::Stopped {
            self.control.start(true);
            self.sync_throttle()?;
        }
        self.store.set_job_skipped(&accepted, false).await?;
        for id in &accepted {
            if !self.forced_queue.contains(id) {
                self.forced_queue.push(*id);
            }
        }
        Ok(format!("forced:{}", accepted.len()))
    }

    async fn apply_retry(&self, jobs: &[JobId]) -> Result<String> {
        let catalog_map = self.catalog_map().await?;
        let mut count = 0usize;
        for id in jobs {
            let job = catalog_map.get(id).ok_or(Error::Missing)?;
            if self.cooldown_jobs.contains(id) {
                return Err(Error::CooldownActive);
            }
            if matches!(job.state, State::Failed | State::Paused) {
                clear_job_signals(self.root, *id)?;
                self.catalog
                    .transition(*id, job.state, State::Queued)
                    .await?;
                self.store.set_job_skipped(&[*id], false).await?;
                count += 1;
            }
        }
        Ok(format!("retried:{count}"))
    }

    async fn apply_reset(&self, jobs: &[JobId], confirmed: bool) -> Result<String> {
        if !confirmed {
            return Err(Error::ConfirmationRequired);
        }
        let catalog_map = self.catalog_map().await?;
        for id in jobs {
            let job = catalog_map.get(id).ok_or(Error::Missing)?;
            if job.state == State::Running || self.active_jobs.contains(id) {
                return Err(Error::ActiveJobRelocationForbidden);
            }
        }
        for id in jobs {
            clean_job_artifacts(self.root, *id)?;
            self.catalog.reset_to_queued(*id).await?;
            self.store.set_job_skipped(&[*id], false).await?;
        }
        Ok(format!("reset:{}", jobs.len()))
    }

    async fn apply_pause_jobs(&self, jobs: &[JobId]) -> Result<String> {
        let catalog_map = self.catalog_map().await?;
        for id in jobs {
            let job = catalog_map.get(id).ok_or(Error::Missing)?;
            if job.state == State::Running || self.active_jobs.contains(id) {
                let dir = job_dir(self.root, *id);
                fs::create_dir_all(&dir)?;
                signals::send(&dir, Signal::Pause)?;
            } else if job.state == State::Queued {
                self.catalog
                    .transition(*id, State::Queued, State::Paused)
                    .await?;
            }
        }
        Ok(format!("paused_jobs:{}", jobs.len()))
    }

    async fn apply_resume_jobs(&self, jobs: &[JobId]) -> Result<String> {
        let catalog_map = self.catalog_map().await?;
        for id in jobs {
            let job = catalog_map.get(id).ok_or(Error::Missing)?;
            clear_job_signals(self.root, *id)?;
            if job.state == State::Paused {
                self.catalog
                    .transition(*id, State::Paused, State::Queued)
                    .await?;
            }
        }
        Ok(format!("resumed_jobs:{}", jobs.len()))
    }

    async fn apply_cancel_jobs(&self, jobs: &[JobId]) -> Result<String> {
        let catalog_map = self.catalog_map().await?;
        for id in jobs {
            let job = catalog_map.get(id).ok_or(Error::Missing)?;
            if job.state == State::Running || self.active_jobs.contains(id) {
                let dir = job_dir(self.root, *id);
                fs::create_dir_all(&dir)?;
                signals::send(&dir, Signal::Cancel)?;
            } else if matches!(job.state, State::Queued | State::Paused) {
                self.catalog
                    .transition(*id, job.state, State::Cancelled)
                    .await?;
            }
        }
        Ok(format!("cancelled_jobs:{}", jobs.len()))
    }

    async fn apply_forget_jobs(&self, jobs: &[JobId]) -> Result<String> {
        let catalog_map = self.catalog_map().await?;
        for id in jobs {
            let job = catalog_map.get(id).ok_or(Error::Missing)?;
            if job.state == State::Running || self.active_jobs.contains(id) {
                return Err(Error::ActiveJobDeleteForbidden);
            }
        }
        for id in jobs {
            let _ = self.catalog.remove_inactive(*id).await?;
            let _ = self.packages.unbind(*id).await;
            self.store.remove_job(*id).await?;
        }
        Ok(format!("forgot_jobs:{}", jobs.len()))
    }

    async fn apply_delete_jobs(&self, jobs: &[JobId], confirmed: bool) -> Result<String> {
        if !confirmed {
            return Err(Error::ConfirmationRequired);
        }
        let catalog_map = self.catalog_map().await?;
        for id in jobs {
            let job = catalog_map.get(id).ok_or(Error::Missing)?;
            if job.state == State::Running || self.active_jobs.contains(id) {
                return Err(Error::ActiveJobDeleteForbidden);
            }
        }
        for id in jobs {
            let removed = self.catalog.remove_inactive(*id).await?;
            let _ = self.packages.unbind(*id).await;
            self.store.remove_job(*id).await?;
            clean_job_artifacts(self.root, *id)?;
            remove_regular_file(&removed.output)?;
        }
        Ok(format!("deleted_jobs:{}", jobs.len()))
    }

    async fn apply_package_priority(
        &self,
        package: &str,
        priority: super::Priority,
    ) -> Result<String> {
        let list = self.packages.list().await?;
        let current = list
            .into_iter()
            .find(|pkg| pkg.name == package)
            .ok_or(Error::Missing)?;
        let updated = Package {
            name: current.name,
            folder: current.folder,
            priority: priority.as_signed(),
        };
        self.packages.edit(package, &updated).await?;
        Ok(format!("pkg_priority:{package}={}", priority.as_signed()))
    }

    async fn apply_move_jobs_to_package(&self, jobs: &[JobId], target: &str) -> Result<String> {
        let list = self.packages.list().await?;
        if !list.iter().any(|pkg| pkg.name == target) {
            return Err(Error::Missing);
        }
        for id in jobs {
            self.packages.bind(*id, target).await?;
        }
        self.store.move_jobs_to_package(jobs, target).await?;
        Ok(format!("moved_to_pkg:{target}"))
    }

    async fn apply_merge_packages(&self, sources: &[String], target: &str) -> Result<String> {
        let list = self.packages.list().await?;
        if !list.iter().any(|pkg| pkg.name == target) {
            return Err(Error::Missing);
        }
        for source in sources {
            if source == target {
                continue;
            }
            let entries = self.store.list_package_jobs(source).await?;
            for entry in entries {
                self.packages.bind(entry.job, target).await?;
            }
            let _ = self.packages.remove(source).await;
        }
        self.store.merge_packages(sources, target).await?;
        Ok(format!("merged_into:{target}"))
    }

    async fn apply_split_package(
        &self,
        source: &str,
        jobs: &[JobId],
        new_package: &str,
    ) -> Result<String> {
        let list = self.packages.list().await?;
        let src = list
            .into_iter()
            .find(|pkg| pkg.name == source)
            .ok_or(Error::Missing)?;
        self.packages
            .add(&Package {
                name: new_package.to_owned(),
                folder: src.folder,
                priority: src.priority,
            })
            .await?;
        for id in jobs {
            self.packages.bind(*id, new_package).await?;
        }
        self.store.split_package(source, jobs, new_package).await?;
        Ok(format!("split_into:{new_package}"))
    }

    async fn apply_edit_waiting(
        &self,
        job_id: JobId,
        new_name: Option<&str>,
        new_dir: Option<&Path>,
    ) -> Result<String> {
        let catalog_map = self.catalog_map().await?;
        let job = catalog_map.get(&job_id).ok_or(Error::Missing)?;
        if job.state == State::Running || self.active_jobs.contains(&job_id) {
            return Err(Error::ActiveJobRelocationForbidden);
        }
        if !matches!(job.state, State::Queued | State::Paused | State::Failed) {
            return Err(Error::ActiveJobRelocationForbidden);
        }
        let target_dir = match new_dir {
            Some(dir) => validate_dir(dir)?,
            None => job
                .output
                .parent()
                .ok_or(Error::InvalidDestination)?
                .to_path_buf(),
        };
        let target_name = match new_name {
            Some(name) => validate_file_name(name)?,
            None => job
                .output
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or(Error::InvalidFileName)?
                .to_owned(),
        };
        let next_output = target_dir.join(target_name);
        if next_output != job.output && next_output.exists() {
            return Err(Error::DestinationExists);
        }
        self.catalog.update_output(job_id, &next_output).await?;
        Ok(format!("edited_waiting:{}", job_id.0))
    }

    async fn apply_stop_mark(&self, input: super::StopMarkInput, toggle: bool) -> Result<String> {
        let mut mark = self.store.stop_mark().await?;
        let active_job = self.active_jobs.iter().copied().min_by_key(|id| id.0);
        if toggle {
            mark.toggle(input, active_job);
        } else {
            mark.set(input, active_job);
        }
        self.store.set_stop_mark(&mark).await?;
        Ok(format!("stop_mark:{}", mark.encode()))
    }

    fn apply_limits(&mut self, patch: &LimitsPatch) -> Result<String> {
        if let Some(bw) = patch.bandwidth {
            self.control.speed.regular_limit = bw;
        }
        if let Some(enabled) = patch.bandwidth_enabled {
            self.control.speed.regular_enabled = enabled;
        }
        if let Some(pause_speed) = patch.pause_speed {
            self.control.speed.pause_speed = pause_speed;
        }
        if let Some(max_jobs) = patch.max_jobs {
            self.max_normal = usize::from(max_jobs.max(1));
        }
        self.sync_throttle()?;
        Ok(format!(
            "limits:effective={}",
            self.control.effective_speed_limit()
        ))
    }

    async fn apply_add_live_job(
        &self,
        url: &str,
        output: &Path,
        package: &str,
        priority: super::Priority,
    ) -> Result<String> {
        let folder = output
            .parent()
            .ok_or(Error::InvalidDestination)?
            .to_path_buf();
        let pkg_list = self.packages.list().await?;
        if !pkg_list.iter().any(|pkg| pkg.name == package) {
            self.packages
                .add(&Package {
                    name: package.to_owned(),
                    folder,
                    priority: 0,
                })
                .await?;
        }
        let job = self.catalog.add(url, output, None).await?;
        self.packages.bind(job.id, package).await?;
        self.store.ensure_job(job.id, package, priority).await?;
        Ok(format!("added_job:{}", job.id.0))
    }

    async fn catalog_map(&self) -> Result<HashMap<JobId, Job>> {
        Ok(self
            .catalog
            .list()
            .await?
            .into_iter()
            .map(|job| (job.id, job))
            .collect())
    }

    async fn order_map(&self) -> Result<HashMap<JobId, super::JobOrderEntry>> {
        Ok(self
            .store
            .list_jobs()
            .await?
            .into_iter()
            .map(|entry| (entry.job, entry))
            .collect())
    }
}

#[must_use]
pub const fn runtime_status_for(
    state: State,
    enabled: bool,
    skipped: bool,
    active: bool,
) -> RuntimeStatus {
    if !enabled {
        return RuntimeStatus::Disabled;
    }
    if skipped && !active && !matches!(state, State::Completed | State::Cancelled) {
        return RuntimeStatus::Skipped;
    }
    match state {
        State::Queued => RuntimeStatus::WaitingSlot,
        State::Running => RuntimeStatus::Running,
        State::Paused => RuntimeStatus::Paused,
        State::Cancelled => RuntimeStatus::Cancelled,
        State::Completed => RuntimeStatus::Completed,
        State::Failed => RuntimeStatus::Failed,
    }
}

pub fn validate_file_name(name: &str) -> Result<String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains(['/', '\\', '\0'])
        || trimmed.len() > 255
    {
        return Err(Error::InvalidFileName);
    }
    Ok(trimmed.to_owned())
}

pub fn validate_dir(dir: &Path) -> Result<PathBuf> {
    if !dir.is_absolute() {
        return Err(Error::InvalidDestination);
    }
    for component in dir.components() {
        if matches!(component, Component::ParentDir) {
            return Err(Error::InvalidDestination);
        }
    }
    Ok(dir.to_path_buf())
}

fn job_dir(root: &Path, id: JobId) -> PathBuf {
    root.join("jobs").join(id.0.to_string())
}

fn clear_job_signals(root: &Path, id: JobId) -> Result<()> {
    let dir = job_dir(root, id);
    if dir.is_dir() {
        signals::clear(&dir)?;
    }
    Ok(())
}

fn clean_job_artifacts(root: &Path, id: JobId) -> Result<()> {
    let dir = job_dir(root, id);
    match dir.symlink_metadata() {
        Ok(meta) if meta.is_dir() => {
            fs::remove_dir_all(&dir)?;
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => (),
        Ok(_) => return Err(Error::InvalidPath),
        Err(err) => return Err(err.into()),
    }
    Ok(())
}

fn remove_regular_file(path: &Path) -> Result<()> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => {
            fs::remove_file(path)?;
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => (),
        Ok(_) => return Err(Error::InvalidDestination),
        Err(err) => return Err(err.into()),
    }
    Ok(())
}

#[must_use]
pub fn carry_stop_mark_on_restart(mark: &StopMark, reached: bool) -> StopMark {
    mark.carry_on_restart(reached)
}
