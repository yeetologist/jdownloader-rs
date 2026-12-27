use crate::Error;
use jd_download::{
    catalog::{Catalog, State},
    checkpoint::JobId,
    direct::Inbox,
    folderwatch::{
        ImportJob, ImportMode, ImportOutcome, JobImporter, JobPriority, ScanReport, TriState,
        WatchRoot, WatchStore,
    },
    packages::{Package, Packages},
    publish::validate_name,
    schedule::{
        ActionDispatcher, Clock, DispatchOutcome, DueRun, ScheduleAction, ScheduleEntry,
        ScheduleRun, ScheduleStore, find_profile,
    },
    signals::{self, Signal},
    throttle,
};
use std::{
    fs, io,
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use url::Url;

const PAUSE_GATE: &str = "daemon.paused";

#[derive(Debug)]
pub struct StepReport {
    #[cfg_attr(not(test), allow(dead_code))]
    pub scan: ScanReport,
    #[cfg_attr(not(test), allow(dead_code))]
    pub runs: Vec<ScheduleRun>,
    pub queue_paused: bool,
    pub start_requested: bool,
}

pub fn is_queue_paused(root: &Path) -> io::Result<bool> {
    match root.join(PAUSE_GATE).symlink_metadata() {
        Ok(meta) if meta.is_file() => Ok(true),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid daemon pause gate",
        )),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err),
    }
}

pub(crate) async fn release_on_start(
    root: &Path,
    store: &jd_download::live_queue::LiveQueueStore,
) -> Result<(), Error> {
    use jd_download::live_queue::QueueCommand;
    let pending = store
        .pending_commands(64)
        .await
        .map_err(|err| Error::from(io::Error::other(err)))?;
    if pending.iter().any(|c| {
        matches!(
            c.command,
            QueueCommand::GlobalStart | QueueCommand::GlobalResume
        )
    }) {
        set_queue_paused(root, false)?;
    }
    Ok(())
}

fn set_queue_paused(root: &Path, paused: bool) -> io::Result<()> {
    let gate = root.join(PAUSE_GATE);
    if paused {
        let mut tmp = NamedTempFile::new_in(root)?;
        writeln!(tmp, "paused")?;
        tmp.as_file().sync_all()?;
        tmp.persist(&gate).map_err(|e| e.error)?;
    } else if let Err(err) = fs::remove_file(&gate)
        && err.kind() != io::ErrorKind::NotFound
    {
        return Err(err);
    }
    Ok(())
}

pub async fn step<C: Clock>(root: &Path, clock: &C, boot_id: &str) -> Result<StepReport, Error> {
    let watch_store = WatchStore::open(&root.join("folderwatch.db")).await?;
    let mut importer = CatalogImporter::new(root.to_path_buf());
    let scan = watch_store.scan(clock, &mut importer).await?;

    let schedule_store = ScheduleStore::open(&root.join("schedules.db")).await?;
    let mut dispatcher = QueueDispatcher::new(root.to_path_buf(), schedule_store.clone());
    let runs = schedule_store.tick(clock, boot_id, &mut dispatcher).await?;

    let queue_paused = is_queue_paused(root)?;
    let start_requested = dispatcher.start_requested || importer.queued_direct;
    Ok(StepReport {
        scan,
        runs,
        queue_paused,
        start_requested,
    })
}

pub struct QueueDispatcher {
    root: PathBuf,
    store: ScheduleStore,
    pub start_requested: bool,
}

impl QueueDispatcher {
    #[must_use]
    pub fn new(root: PathBuf, store: ScheduleStore) -> Self {
        Self {
            root,
            store,
            start_requested: false,
        }
    }

    async fn signal_and_transition(&self, target: Signal) -> Result<usize, String> {
        let db = self.root.join("catalog.db");
        if !db.exists() {
            return Ok(0);
        }
        let catalog = Catalog::open(&db).await.map_err(|e| e.to_string())?;
        let jobs = catalog.list().await.map_err(|e| e.to_string())?;
        let mut affected = 0_usize;
        for job in jobs {
            match (target, job.state) {
                (Signal::Pause, State::Running) => {
                    let dir = self.root.join(job.id.0.to_string());
                    if dir.is_dir() {
                        signals::send(&dir, Signal::Pause).map_err(|e| e.to_string())?;
                        affected += 1;
                    }
                }
                (Signal::Pause, State::Queued) => {
                    let paused = catalog
                        .transition(job.id, State::Queued, State::Paused)
                        .await;
                    affected += usize::from(paused.is_ok());
                }
                _ => (),
            }
        }
        Ok(affected)
    }

    async fn resume_paused_jobs(&self) -> Result<usize, String> {
        let db = self.root.join("catalog.db");
        if !db.exists() {
            return Ok(0);
        }
        let catalog = Catalog::open(&db).await.map_err(|e| e.to_string())?;
        let jobs = catalog.list().await.map_err(|e| e.to_string())?;
        let mut resumed = 0_usize;
        for job in jobs {
            if job.state == State::Paused
                && catalog
                    .transition(job.id, State::Paused, State::Queued)
                    .await
                    .is_ok()
            {
                resumed += 1;
            }
        }
        Ok(resumed)
    }

    async fn set_package_state(&self, package: &str, enabled: bool) -> Result<usize, String> {
        let pkg_db = self.root.join("packages.db");
        let cat_db = self.root.join("catalog.db");
        if !pkg_db.exists() || !cat_db.exists() {
            return Ok(0);
        }
        let packages = Packages::open(&pkg_db).await.map_err(|e| e.to_string())?;
        let assignments = packages.assignments().await.map_err(|e| e.to_string())?;
        let catalog = Catalog::open(&cat_db).await.map_err(|e| e.to_string())?;
        let jobs = catalog.list().await.map_err(|e| e.to_string())?;
        let mut changed = 0_usize;
        for job in jobs {
            let belongs = assignments.get(&job.id).is_some_and(|p| p.name == package);
            if !belongs {
                continue;
            }
            if enabled {
                if job.state == State::Paused
                    && catalog
                        .transition(job.id, State::Paused, State::Queued)
                        .await
                        .is_ok()
                {
                    changed += 1;
                }
            } else if job.state == State::Queued {
                if catalog
                    .transition(job.id, State::Queued, State::Paused)
                    .await
                    .is_ok()
                {
                    changed += 1;
                }
            } else if job.state == State::Running {
                let dir = self.root.join(job.id.0.to_string());
                if dir.is_dir() {
                    signals::send(&dir, Signal::Pause).map_err(|e| e.to_string())?;
                    changed += 1;
                }
            }
        }
        Ok(changed)
    }

    fn update_concurrency(
        &self,
        jobs: Option<u16>,
        per_host: Option<u16>,
        connections: Option<u16>,
    ) -> Result<String, String> {
        let path = self.root.join("desktop-settings.json");
        let mut value = if path.exists() {
            let raw = fs::read(&path).map_err(|e| e.to_string())?;
            serde_json::from_slice::<serde_json::Value>(&raw).map_err(|e| e.to_string())?
        } else {
            serde_json::json!({
                "version": 4,
                "light": false,
                "extract": false,
                "jobs": 3,
                "per_host": 1,
                "per_host_enabled": false,
                "connections": 1,
                "directory": ""
            })
        };
        let obj = value
            .as_object_mut()
            .ok_or_else(|| "invalid desktop-settings.json object".to_owned())?;
        if let Some(j) = jobs {
            obj.insert("jobs".to_owned(), serde_json::json!(j));
        }
        if let Some(p) = per_host {
            obj.insert("per_host".to_owned(), serde_json::json!(p));
        }
        if let Some(c) = connections {
            obj.insert("connections".to_owned(), serde_json::json!(c));
        }
        let bytes = serde_json::to_vec_pretty(&value).map_err(|e| e.to_string())?;
        let mut tmp = NamedTempFile::new_in(&self.root).map_err(|e| e.to_string())?;
        tmp.write_all(&bytes).map_err(|e| e.to_string())?;
        tmp.as_file().sync_all().map_err(|e| e.to_string())?;
        tmp.persist(&path).map_err(|e| e.error.to_string())?;
        Ok(format!(
            "updated concurrency jobs={jobs:?} per_host={per_host:?} connections={connections:?}"
        ))
    }
}

impl ActionDispatcher for QueueDispatcher {
    async fn dispatch(
        &mut self,
        entry: &ScheduleEntry,
        due: &DueRun,
    ) -> Result<DispatchOutcome, String> {
        let detail = match &entry.action {
            ScheduleAction::StartQueue => {
                set_queue_paused(&self.root, false).map_err(|e| e.to_string())?;
                jd_download::live_queue::LiveQueueStore::submit(
                    &self.root.join("live_queue.db"),
                    &jd_download::live_queue::QueueCommand::GlobalStart,
                )
                .await
                .map_err(|e| e.to_string())?;
                self.start_requested = true;
                "queue start requested".to_owned()
            }
            ScheduleAction::PauseQueue => {
                set_queue_paused(&self.root, true).map_err(|e| e.to_string())?;
                let count = self.signal_and_transition(Signal::Pause).await?;
                format!("queue paused ({count} job(s) affected)")
            }
            ScheduleAction::ResumeQueue => {
                set_queue_paused(&self.root, false).map_err(|e| e.to_string())?;
                let count = self.resume_paused_jobs().await?;
                self.start_requested = true;
                format!("queue resumed ({count} job(s) resumed)")
            }
            ScheduleAction::StopQueue => {
                set_queue_paused(&self.root, true).map_err(|e| e.to_string())?;
                jd_download::live_queue::LiveQueueStore::submit(
                    &self.root.join("live_queue.db"),
                    &jd_download::live_queue::QueueCommand::GlobalSafeStop,
                )
                .await
                .map_err(|e| e.to_string())?;
                let count = self.signal_and_transition(Signal::Pause).await?;
                format!("queue stopped ({count} job(s) paused)")
            }
            ScheduleAction::SetPackageState { package, enabled } => {
                let count = self.set_package_state(package, *enabled).await?;
                if *enabled {
                    self.start_requested = true;
                }
                format!("package {package} enabled={enabled} ({count} job(s) updated)")
            }
            ScheduleAction::SetSpeedLimit {
                bytes_per_second,
                job_id,
            } => {
                throttle::set(&self.root, job_id.map(JobId), *bytes_per_second)
                    .map_err(|e| e.to_string())?;
                format!("speed limit set to {bytes_per_second} B/s (job={job_id:?})")
            }
            ScheduleAction::SetConcurrency {
                jobs,
                per_host,
                connections,
            } => self.update_concurrency(*jobs, *per_host, *connections)?,
            ScheduleAction::Notify { title, message } => {
                let rec = self
                    .store
                    .record_notification(entry.id, title, message, due.scheduled_at)
                    .await
                    .map_err(|e| e.to_string())?;
                format!("notification #{} recorded: {}", rec.id, rec.title)
            }
            ScheduleAction::ApplySpeedProfile { profile_name } => {
                let profile = find_profile(&self.root, profile_name).map_err(|e| e.to_string())?;
                if let Some(limit) = profile.global_limit_bps {
                    throttle::set(&self.root, None, limit).map_err(|e| e.to_string())?;
                }
                if profile.max_jobs.is_some()
                    || profile.per_host.is_some()
                    || profile.connections.is_some()
                {
                    let _ = self.update_concurrency(
                        profile.max_jobs,
                        profile.per_host,
                        profile.connections,
                    )?;
                }
                activate_profile(&self.root, &profile.name)?;
                format!(
                    "applied speed profile {} (limit={:?}, jobs={:?}, per_host={:?}, connections={:?})",
                    profile.name,
                    profile.global_limit_bps,
                    profile.max_jobs,
                    profile.per_host,
                    profile.connections
                )
            }
        };
        Ok(DispatchOutcome { detail })
    }
}

fn activate_profile(root: &Path, name: &str) -> Result<(), String> {
    let mut store =
        jd_download::insights::profiles::ProfileStore::load(root).map_err(|e| e.to_string())?;
    store.activate(name).map_err(|e| e.to_string())?;
    store.save(root).map_err(|e| e.to_string())
}

pub struct CatalogImporter {
    root: PathBuf,
    pub queued_direct: bool,
}

impl CatalogImporter {
    #[must_use]
    pub const fn new(root: PathBuf) -> Self {
        Self {
            root,
            queued_direct: false,
        }
    }

    async fn ensure_package(
        &self,
        packages: &Packages,
        name: &str,
        folder: &Path,
        priority: i32,
    ) -> Result<PathBuf, String> {
        let list = packages.list().await.map_err(|e| e.to_string())?;
        if let Some(existing) = list.into_iter().find(|p| p.name == name) {
            return Ok(existing.folder);
        }
        fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let canonical = folder.canonicalize().map_err(|e| e.to_string())?;
        let pkg = Package {
            name: name.to_owned(),
            folder: canonical.clone(),
            priority,
        };
        packages.add(&pkg).await.map_err(|e| e.to_string())?;
        Ok(canonical)
    }
}

#[derive(Default)]
struct WatchCounts {
    imported: usize,
    duplicates: usize,
    filtered: usize,
    rejected: usize,
    notes: Vec<String>,
}

impl WatchCounts {
    fn reject(&mut self, url: &Url, reason: &str) {
        self.rejected += 1;
        if self.notes.len() < 10 {
            self.notes
                .push(format!("{} ({reason})", sanitize_watch_url(url)));
        }
    }

    fn finish(self, prefix: String) -> Result<ImportOutcome, String> {
        let diagnostics = if self.rejected == 0 {
            prefix
        } else {
            let detail = self.notes.join("; ");
            let extra = self.rejected.saturating_sub(self.notes.len());
            if extra > 0 {
                format!(
                    "{prefix}, rejected {} unsupported link(s): {detail} (+{extra} more)",
                    self.rejected
                )
            } else {
                format!(
                    "{prefix}, rejected {} unsupported link(s): {detail}",
                    self.rejected
                )
            }
        };
        if self.imported == 0 && self.duplicates == 0 && self.filtered == 0 && self.rejected > 0 {
            return Err(diagnostics);
        }
        Ok(ImportOutcome {
            imported_count: self.imported,
            skipped_duplicates: self.duplicates,
            diagnostics,
        })
    }
}

fn sanitize_watch_url(url: &Url) -> String {
    let mut out = format!("{}://", url.scheme());
    if let Some(host) = url.host_str() {
        out.push_str(host);
    }
    if let Some(port) = url.port() {
        out.push(':');
        out.push_str(&port.to_string());
    }
    out.push_str(url.path());
    out
}

fn canonical_watch_url(url: Url) -> Url {
    if jd_download::pixeldrain::is_entry(&url) {
        jd_download::pixeldrain::canonical(&url).unwrap_or(url)
    } else if let Some(canon) = jd_download::decrypters::canonical(&url) {
        canon
    } else {
        url
    }
}

fn apply_watch_filter(
    rules: &crate::collection::Rules,
    url: &Url,
    filtered: &mut Vec<crate::collection::Filtered>,
    counts: &mut WatchCounts,
) -> Result<bool, String> {
    match rules.filter(url).map_err(|e| e.to_string())? {
        crate::collection::Verdict::Allowed => Ok(true),
        crate::collection::Verdict::Filtered(entry) => {
            if !filtered.contains(&entry) {
                filtered.push(entry);
            }
            counts.filtered += 1;
            Ok(false)
        }
        crate::collection::Verdict::Rejected(_) => Ok(false),
    }
}

impl CatalogImporter {
    async fn import_to_linkgrabber(
        &self,
        watch_root: &WatchRoot,
        jobs: &[ImportJob],
        rules: &crate::collection::Rules,
        filtered: &mut Vec<crate::collection::Filtered>,
    ) -> Result<ImportOutcome, String> {
        let inbox = Inbox::open(&self.root.join("links.db"))
            .await
            .map_err(|e| e.to_string())?;
        let mut seen = crate::collection_cli::snapshot(&self.root)
            .await
            .map_err(|e| e.to_string())?
            .index;
        let watch_store = WatchStore::open(&self.root.join("folderwatch.db"))
            .await
            .map_err(|e| e.to_string())?;
        let mut counts = WatchCounts::default();

        for job in jobs {
            for raw_url in &job.urls {
                let Ok(parsed) = Url::parse(raw_url) else {
                    counts.rejected += 1;
                    continue;
                };
                let url = canonical_watch_url(parsed);
                if !apply_watch_filter(rules, &url, filtered, &mut counts)? {
                    continue;
                }
                match crate::collection_cli::classify(&seen, &url) {
                    crate::collection_cli::Classified::InInbox => {
                        counts.duplicates += 1;
                        continue;
                    }
                    crate::collection_cli::Classified::Duplicate(entry) => {
                        if !filtered.iter().any(|f| f.url == entry.url) {
                            filtered.push(entry);
                        }
                        counts.duplicates += 1;
                        continue;
                    }
                    crate::collection_cli::Classified::Fresh(_) => (),
                }
                stage_watch_url(
                    &inbox,
                    &watch_store,
                    &mut seen,
                    watch_root,
                    job,
                    &url,
                    &mut counts,
                )
                .await?;
            }
        }
        let prefix = format!(
            "staged {} link(s) in LinkGrabber, skipped {} duplicate(s), filtered {}",
            counts.imported, counts.duplicates, counts.filtered
        );
        counts.finish(prefix)
    }
}

async fn stage_watch_url(
    inbox: &Inbox,
    watch_store: &WatchStore,
    seen: &mut jd_download::collection::identity::Index,
    watch_root: &WatchRoot,
    job: &ImportJob,
    url: &Url,
    counts: &mut WatchCounts,
) -> Result<(), String> {
    let dest = job
        .download_folder
        .as_deref()
        .or(watch_root.destination_dir.as_deref());
    let priority = job.priority.map(JobPriority::as_i32);
    let root_id = watch_root.id;
    let package_name = job.package_name.as_deref();
    match inbox.insert(url).await {
        Ok(true) => {
            counts.imported += 1;
            seen.insert(jd_download::collection::identity::Record {
                place: jd_download::collection::identity::Place::Inbox,
                reference: 0,
                state: None,
                evidence: jd_download::collection::identity::Evidence {
                    url: Some(url.clone()),
                    ..Default::default()
                },
            });
            if dest.is_some() || package_name.is_some() || priority.is_some() {
                watch_store
                    .record_staged_destination(
                        url.as_str(),
                        root_id,
                        dest,
                        package_name,
                        priority,
                        chrono::Utc::now(),
                    )
                    .await
                    .map_err(|e| e.to_string())?;
            }
            Ok(())
        }
        Ok(false) => {
            counts.duplicates += 1;
            Ok(())
        }
        Err(jd_download::direct::InboxError::InvalidUrl) => {
            counts.reject(url, "unsupported query or fragment");
            Ok(())
        }
        Err(err) => Err(err.to_string()),
    }
}

impl CatalogImporter {
    async fn import_direct_queue(
        &mut self,
        watch_root: &WatchRoot,
        jobs: &[ImportJob],
        rules: &crate::collection::Rules,
        filtered: &mut Vec<crate::collection::Filtered>,
    ) -> Result<ImportOutcome, String> {
        let default_dir = self.root.join("downloads");
        fs::create_dir_all(&default_dir).map_err(|e| e.to_string())?;
        let catalog = Catalog::open(&self.root.join("catalog.db"))
            .await
            .map_err(|e| e.to_string())?;
        let packages = Packages::open(&self.root.join("packages.db"))
            .await
            .map_err(|e| e.to_string())?;
        let mut counts = WatchCounts::default();

        for job in jobs {
            let target_dir = self
                .resolve_direct_dir(&packages, watch_root, job, &default_dir)
                .await?;
            let start_paused = job.enabled == TriState::False || job.auto_start == TriState::False;
            let single_url = job.urls.len() == 1;

            for raw_url in &job.urls {
                let Ok(parsed) = Url::parse(raw_url) else {
                    counts.rejected += 1;
                    continue;
                };
                let url = canonical_watch_url(parsed);
                if !apply_watch_filter(rules, &url, filtered, &mut counts)? {
                    continue;
                }
                let leaf = derive_leaf(
                    url.as_str(),
                    if single_url {
                        job.filename.as_deref()
                    } else {
                        None
                    },
                );
                let output = target_dir.join(leaf);
                match catalog.add(url.as_str(), &output, None).await {
                    Ok(added) => {
                        counts.imported += 1;
                        self.queued_direct = true;
                        if let Some(pkg_name) = &job.package_name {
                            packages
                                .bind(added.id, pkg_name)
                                .await
                                .map_err(|e| e.to_string())?;
                        }
                        if start_paused {
                            let _ = catalog
                                .transition(added.id, State::Queued, State::Paused)
                                .await;
                        }
                    }
                    Err(jd_download::catalog::Error::Duplicate) => counts.duplicates += 1,
                    Err(jd_download::catalog::Error::InvalidUrl) => {
                        counts.reject(&url, "unsupported URL for direct queue");
                    }
                    Err(err) => return Err(err.to_string()),
                }
            }
        }
        let prefix = format!(
            "imported {} job(s), skipped {} duplicate(s)",
            counts.imported, counts.duplicates
        );
        counts.finish(prefix)
    }

    async fn resolve_direct_dir(
        &self,
        packages: &Packages,
        watch_root: &WatchRoot,
        job: &ImportJob,
        default_dir: &Path,
    ) -> Result<PathBuf, String> {
        let base_dir = job
            .download_folder
            .as_deref()
            .or(watch_root.destination_dir.as_deref())
            .unwrap_or(default_dir);
        fs::create_dir_all(base_dir).map_err(|e| e.to_string())?;
        let target_dir = base_dir.canonicalize().map_err(|e| e.to_string())?;
        if let Some(pkg_name) = &job.package_name {
            let priority = job.priority.map_or(0, JobPriority::as_i32);
            let pkg_folder = if job.download_folder.is_some() {
                target_dir.clone()
            } else {
                target_dir.join(pkg_name)
            };
            return self
                .ensure_package(packages, pkg_name, &pkg_folder, priority)
                .await;
        }
        Ok(target_dir)
    }
}

impl JobImporter for CatalogImporter {
    async fn import_jobs(
        &mut self,
        watch_root: &WatchRoot,
        _source_path: &Path,
        jobs: &[ImportJob],
    ) -> Result<ImportOutcome, String> {
        let rules = crate::collection::Rules::load(&self.root)
            .await
            .map_err(|e| e.to_string())?;
        let _guard =
            crate::collection::Guard::acquire(&self.root, crate::collection::FILTERED_LOCK_NAME)
                .map_err(|e| e.to_string())?;
        let mut filtered = crate::collection::filtered(&self.root).map_err(|e| e.to_string())?;
        let before = filtered.len();

        let outcome = match watch_root.import_mode {
            ImportMode::LinkGrabber => {
                self.import_to_linkgrabber(watch_root, jobs, &rules, &mut filtered)
                    .await?
            }
            ImportMode::DirectQueue => {
                self.import_direct_queue(watch_root, jobs, &rules, &mut filtered)
                    .await?
            }
        };

        if filtered.len() != before {
            crate::collection::save_filtered(&self.root, &filtered).map_err(|e| e.to_string())?;
        }
        Ok(outcome)
    }
}

fn derive_leaf(raw_url: &str, explicit_name: Option<&str>) -> String {
    if let Some(name) = explicit_name
        && validate_name(name).is_ok()
    {
        return name.to_owned();
    }
    if let Ok(parsed) = Url::parse(raw_url)
        && let Some(segment) = parsed.path_segments().and_then(Iterator::last)
        && !segment.is_empty()
        && validate_name(segment).is_ok()
    {
        return segment.to_owned();
    }
    let mut hash = 14_695_981_039_346_656_037_u64;
    for byte in raw_url.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(1_099_511_628_211);
    }
    format!("download-{hash:016x}.bin")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, Duration, TimeZone, Utc};
    use jd_download::{
        folderwatch::WatchRootSpec,
        schedule::{DstPolicy, ManualClock, MissedRunPolicy, ScheduleSpec, Trigger},
    };
    use tempfile::tempdir;

    fn make_spec(name: &str, trigger: Trigger, action: ScheduleAction) -> ScheduleSpec {
        ScheduleSpec {
            name: name.to_owned(),
            enabled: true,
            trigger,
            timezone: "UTC".to_owned(),
            dst: DstPolicy::default(),
            window: None,
            missed: MissedRunPolicy::Skip,
            action,
        }
    }

    #[tokio::test]
    async fn scheduled_stop_pauses_resumably_and_a_live_start_releases_the_gate() {
        use jd_download::live_queue::{LiveQueueStore, QueueCommand};
        let dir = tempdir().unwrap();
        let root = dir.path().join("state");
        fs::create_dir_all(&root).unwrap();
        let clock = ManualClock::new(Utc.with_ymd_and_hms(2026, 7, 1, 9, 0, 0).unwrap());
        let store = ScheduleStore::open(&root.join("schedules.db"))
            .await
            .unwrap();
        let at = Utc.with_ymd_and_hms(2026, 7, 1, 9, 0, 0).unwrap();
        store
            .add(
                make_spec(
                    "stop",
                    Trigger::Once { at_utc: at },
                    ScheduleAction::StopQueue,
                ),
                clock.now(),
            )
            .await
            .unwrap();
        let catalog = Catalog::open(&root.join("catalog.db")).await.unwrap();
        let job = catalog
            .add("http://127.0.0.1:1/a.bin", &dir.path().join("a.bin"), None)
            .await
            .unwrap();
        catalog
            .transition(job.id, State::Queued, State::Running)
            .await
            .unwrap();
        let job_dir = root.join(job.id.0.to_string());
        fs::create_dir_all(&job_dir).unwrap();
        let report = step(&root, &clock, "boot-1").await.unwrap();
        assert_eq!(report.runs.len(), 1);
        assert!(report.queue_paused);
        assert_eq!(signals::pending(&job_dir).unwrap(), Some(Signal::Pause));
        LiveQueueStore::submit(&root.join("live_queue.db"), &QueueCommand::GlobalStart)
            .await
            .unwrap();
        let (live, _lock) = LiveQueueStore::open_exclusive(&root.join("live_queue.db"))
            .await
            .unwrap();
        let pending = live.pending_commands(8).await.unwrap();
        assert!(matches!(pending[0].command, QueueCommand::GlobalSafeStop));
        release_on_start(&root, &live).await.unwrap();
        assert!(!is_queue_paused(&root).unwrap());
    }

    async fn seed_schedules(root: &Path, now: DateTime<Utc>) {
        let store = ScheduleStore::open(&root.join("schedules.db"))
            .await
            .unwrap();
        let t1 = Utc.with_ymd_and_hms(2026, 7, 1, 9, 1, 0).unwrap();
        let t2 = Utc.with_ymd_and_hms(2026, 7, 1, 9, 2, 0).unwrap();
        for spec in [
            make_spec(
                "limit",
                Trigger::Startup,
                ScheduleAction::SetSpeedLimit {
                    bytes_per_second: 128_000,
                    job_id: None,
                },
            ),
            make_spec(
                "pause-all",
                Trigger::Once { at_utc: t1 },
                ScheduleAction::PauseQueue,
            ),
            make_spec(
                "resume-pkg",
                Trigger::Once { at_utc: t2 },
                ScheduleAction::SetPackageState {
                    package: "PkgOne".to_owned(),
                    enabled: true,
                },
            ),
        ] {
            store.add(spec, now).await.unwrap();
        }
    }

    #[tokio::test]
    async fn daemon_step_combines_watch_schedule_running_job_and_crash_recovery() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("state");
        let watch_dir = dir.path().join("watch");
        let processed_dir = dir.path().join("processed");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&watch_dir).unwrap();

        let clock = ManualClock::new(Utc.with_ymd_and_hms(2026, 7, 1, 9, 0, 0).unwrap());
        let watch_store = WatchStore::open(&root.join("folderwatch.db"))
            .await
            .unwrap();
        let mut wspec = WatchRootSpec::new(watch_dir.clone());
        wspec.import_mode = ImportMode::DirectQueue;
        wspec.processed_dir = Some(processed_dir.clone());
        wspec.stability_secs = 2;
        watch_store.add_root(wspec, clock.now()).await.unwrap();
        seed_schedules(&root, clock.now()).await;

        let crawl = watch_dir.join("job.crawljob");
        fs::write(
            &crawl,
            "packageName=PkgOne\ntext=http://127.0.0.1:1/file.bin\nautoStart=TRUE\n",
        )
        .unwrap();

        let r1 = step(&root, &clock, "boot-1").await.unwrap();
        assert_eq!(r1.scan.pending_stability, 1);
        assert_eq!(r1.runs.len(), 1);
        assert_eq!(
            fs::read_to_string(root.join("bandwidth")).unwrap().trim(),
            "128000"
        );

        clock.advance(Duration::seconds(3));
        let r2 = step(&root, &clock, "boot-1").await.unwrap();
        assert_eq!(r2.scan.imported.len(), 1);
        assert_eq!(r2.runs.len(), 0);
        assert!(!crawl.exists());
        assert!(processed_dir.join("job.crawljob").exists());

        let catalog = Catalog::open(&root.join("catalog.db")).await.unwrap();
        let jobs = catalog.list().await.unwrap();
        assert_eq!(jobs.len(), 1);
        catalog
            .transition(jobs[0].id, State::Queued, State::Running)
            .await
            .unwrap();
        let job_dir = root.join(jobs[0].id.0.to_string());
        fs::create_dir_all(&job_dir).unwrap();

        clock.set(Utc.with_ymd_and_hms(2026, 7, 1, 9, 1, 5).unwrap());
        let r3 = step(&root, &clock, "boot-1").await.unwrap();
        assert_eq!(r3.runs.len(), 1);
        assert!(r3.queue_paused);
        assert_eq!(signals::pending(&job_dir).unwrap(), Some(Signal::Pause));

        catalog
            .transition(jobs[0].id, State::Running, State::Paused)
            .await
            .unwrap();
        clock.set(Utc.with_ymd_and_hms(2026, 7, 1, 9, 2, 5).unwrap());
        let r4 = step(&root, &clock, "boot-1").await.unwrap();
        assert_eq!(r4.runs.len(), 1);
        assert_eq!(catalog.list().await.unwrap()[0].state, State::Queued);

        fs::write(
            watch_dir.join("dup.crawljob"),
            "packageName=PkgOne\ntext=http://127.0.0.1:1/file.bin\nautoStart=TRUE\n",
        )
        .unwrap();
        clock.advance(Duration::seconds(1));
        let _ = step(&root, &clock, "boot-crash-2").await.unwrap();
        clock.advance(Duration::seconds(3));
        let r5 = step(&root, &clock, "boot-crash-2").await.unwrap();
        assert_eq!(r5.scan.deduplicated, 1);
        assert_eq!(catalog.list().await.unwrap().len(), 1);
    }
}
