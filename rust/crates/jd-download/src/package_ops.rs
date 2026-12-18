mod control;
mod destination;

pub use control::{
    DeleteMode, DeleteOptions, DeleteReport, PackageControlReport, cancel_packages,
    delete_packages, pause_packages, resume_packages, retry_packages,
};
pub use destination::{
    DestinationApplyReport, DestinationDisposition, DestinationOptions, DestinationPlan,
    DestinationPlanEntry, DestinationPolicy, apply_destination, preview_destination,
};

use crate::{
    catalog::{self, Catalog, State},
    checkpoint::JobId,
    live_queue::{self, LiveQueueStore, PackageMoveOp, Priority, QueueCommand},
    packages::{self, Package, Packages},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt, io,
    path::{Path, PathBuf},
};

#[derive(Debug, Eq, PartialEq)]
pub enum Error {
    InvalidName,
    InvalidFolder,
    InsideStateRoot,
    MissingPackage(String),
    DuplicatePackage(String),
    EmptySelection,
    ActiveJobRefused(u64),
    PauseTimeout(u64),
    ConfirmationRequired,
    FileDeletionConfirmationRequired,
    DestinationConflict(String),
    UnsafePartial(String),
    InsufficientSpace(String),
    Catalog(catalog::Error),
    Packages(packages::Error),
    LiveQueue(live_queue::Error),
    Io(io::ErrorKind),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName => f.write_str("invalid package name"),
            Self::InvalidFolder => f.write_str("invalid destination folder"),
            Self::InsideStateRoot => {
                f.write_str("destination folder must not reside inside state directory")
            }
            Self::MissingPackage(name) => write!(f, "package not found: {name}"),
            Self::DuplicatePackage(name) => write!(f, "package already exists: {name}"),
            Self::EmptySelection => f.write_str("no packages or jobs selected"),
            Self::ActiveJobRefused(id) => {
                write!(
                    f,
                    "active job #{id} requires explicit pause or cancellation first"
                )
            }
            Self::PauseTimeout(id) => {
                write!(f, "timed out waiting for active job #{id} to pause safely")
            }
            Self::ConfirmationRequired => f.write_str("explicit confirmation is required"),
            Self::FileDeletionConfirmationRequired => {
                f.write_str("separate confirmation is required before deleting files on disk")
            }
            Self::DestinationConflict(msg) => write!(f, "destination conflict: {msg}"),
            Self::UnsafePartial(msg) => write!(f, "unsafe partial state: {msg}"),
            Self::InsufficientSpace(msg) => write!(f, "insufficient disk space: {msg}"),
            Self::Catalog(err) => write!(f, "catalog error: {err}"),
            Self::Packages(err) => write!(f, "package store error: {err}"),
            Self::LiveQueue(err) => write!(f, "live queue error: {err}"),
            Self::Io(kind) => write!(f, "filesystem error: {kind}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<catalog::Error> for Error {
    fn from(value: catalog::Error) -> Self {
        Self::Catalog(value)
    }
}

impl From<packages::Error> for Error {
    fn from(value: packages::Error) -> Self {
        match value {
            packages::Error::InvalidName => Self::InvalidName,
            packages::Error::InvalidFolder => Self::InvalidFolder,
            other => Self::Packages(other),
        }
    }
}

impl From<live_queue::Error> for Error {
    fn from(value: live_queue::Error) -> Self {
        Self::LiveQueue(value)
    }
}

impl From<io::Error> for Error {
    fn from(value: io::Error) -> Self {
        Self::Io(value.kind())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct JobMetricSample {
    pub state: JobMetricState,
    pub done_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_bps: u64,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum JobMetricState {
    #[default]
    Queued,
    Running,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

impl JobMetricState {
    #[must_use]
    pub const fn from_catalog(state: State) -> Self {
        match state {
            State::Queued => Self::Queued,
            State::Running => Self::Running,
            State::Paused => Self::Paused,
            State::Completed => Self::Completed,
            State::Failed => Self::Failed,
            State::Cancelled => Self::Cancelled,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct AggregateMetrics {
    pub total_jobs: usize,
    pub active_jobs: usize,
    pub queued_jobs: usize,
    pub paused_jobs: usize,
    pub completed_jobs: usize,
    pub failed_jobs: usize,
    pub cancelled_jobs: usize,
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub has_unknown_size: bool,
    pub speed_bps: u64,
    pub progress_permille: Option<u16>,
    pub eta_secs: Option<u64>,
}

#[must_use]
pub fn aggregate_metrics(samples: &[JobMetricSample]) -> AggregateMetrics {
    let mut metrics = AggregateMetrics {
        total_jobs: samples.len(),
        ..AggregateMetrics::default()
    };
    let mut max_single_eta: u64 = 0;
    for sample in samples {
        match sample.state {
            JobMetricState::Queued => metrics.queued_jobs += 1,
            JobMetricState::Running => metrics.active_jobs += 1,
            JobMetricState::Paused => metrics.paused_jobs += 1,
            JobMetricState::Completed => metrics.completed_jobs += 1,
            JobMetricState::Failed => metrics.failed_jobs += 1,
            JobMetricState::Cancelled => metrics.cancelled_jobs += 1,
        }
        metrics.done_bytes = metrics.done_bytes.saturating_add(sample.done_bytes);
        if let Some(total) = sample.total_bytes {
            metrics.total_bytes = metrics.total_bytes.saturating_add(total);
            if sample.state == JobMetricState::Running && sample.speed_bps > 0 {
                let left = total.saturating_sub(sample.done_bytes);
                let single_eta = left / sample.speed_bps;
                max_single_eta = max_single_eta.max(single_eta);
            }
        } else {
            metrics.has_unknown_size = true;
        }
        if sample.state == JobMetricState::Running {
            metrics.speed_bps = metrics.speed_bps.saturating_add(sample.speed_bps);
        }
    }
    if metrics.total_jobs > 0 && metrics.completed_jobs == metrics.total_jobs {
        metrics.progress_permille = Some(1000);
    } else if metrics.total_bytes > 0 {
        let clamped = metrics.done_bytes.min(metrics.total_bytes);
        metrics.progress_permille =
            u16::try_from(u128::from(clamped) * 1000 / u128::from(metrics.total_bytes)).ok();
    }
    if metrics.active_jobs > 0
        && metrics.speed_bps > 0
        && !metrics.has_unknown_size
        && metrics.total_bytes >= metrics.done_bytes
    {
        let package_eta = (metrics.total_bytes - metrics.done_bytes) / metrics.speed_bps;
        metrics.eta_secs = Some(max_single_eta.max(package_eta));
    }
    metrics
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PackageNode {
    pub name: String,
    pub folder: PathBuf,
    pub priority: i32,
    pub position: usize,
    pub jobs: Vec<u64>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct PackageTreeSnapshot {
    pub version: u32,
    pub packages: Vec<PackageNode>,
    pub unassigned: Vec<u64>,
}

pub async fn build_tree(
    packages: &Packages,
    catalog: &Catalog,
    live_queue_path: Option<&Path>,
) -> Result<PackageTreeSnapshot> {
    let mut pkg_list = packages.list().await?;
    let assignments = packages.assignments().await?;
    let jobs = catalog.list().await?;
    let (pkg_order, job_order) = load_orders(live_queue_path).await?;
    pkg_list.sort_by(|a, b| {
        let oa = pkg_order.get(&a.name).copied().unwrap_or(i64::MAX);
        let ob = pkg_order.get(&b.name).copied().unwrap_or(i64::MAX);
        oa.cmp(&ob)
            .then_with(|| b.priority.cmp(&a.priority))
            .then_with(|| a.name.cmp(&b.name))
    });
    let mut members: HashMap<String, Vec<u64>> = HashMap::new();
    let mut unassigned = Vec::new();
    for job in &jobs {
        if let Some(pkg) = assignments.get(&job.id) {
            members.entry(pkg.name.clone()).or_default().push(job.id.0);
        } else {
            unassigned.push(job.id.0);
        }
    }
    for list in members.values_mut() {
        list.sort_by(|a, b| {
            let oa = job_order.get(a).copied().unwrap_or(i64::MAX);
            let ob = job_order.get(b).copied().unwrap_or(i64::MAX);
            oa.cmp(&ob).then_with(|| a.cmp(b))
        });
    }
    unassigned.sort_by(|a, b| {
        let oa = job_order.get(a).copied().unwrap_or(i64::MAX);
        let ob = job_order.get(b).copied().unwrap_or(i64::MAX);
        oa.cmp(&ob).then_with(|| a.cmp(b))
    });
    let nodes = pkg_list
        .into_iter()
        .enumerate()
        .map(|(position, pkg)| {
            let jobs = members.remove(&pkg.name).unwrap_or_default();
            PackageNode {
                name: pkg.name,
                folder: pkg.folder,
                priority: pkg.priority,
                position,
                jobs,
            }
        })
        .collect();
    Ok(PackageTreeSnapshot {
        version: 1,
        packages: nodes,
        unassigned,
    })
}

async fn load_orders(
    live_queue_path: Option<&Path>,
) -> Result<(HashMap<String, i64>, HashMap<u64, i64>)> {
    let Some(path) = live_queue_path.filter(|p| p.exists()) else {
        return Ok((HashMap::new(), HashMap::new()));
    };
    let (store, _guard) = LiveQueueStore::open_exclusive(path).await?;
    let pkg_order = store
        .list_packages()
        .await?
        .into_iter()
        .map(|entry| (entry.name, entry.position))
        .collect();
    let job_order = store
        .list_jobs()
        .await?
        .into_iter()
        .map(|entry| (entry.job.0, entry.position))
        .collect();
    Ok((pkg_order, job_order))
}

pub async fn rename_package_immediate(
    packages: &Packages,
    live_queue_path: Option<&Path>,
    old_name: &str,
    new_name: &str,
) -> Result<()> {
    validate_package_name(old_name)?;
    validate_package_name(new_name)?;
    let list = packages.list().await?;
    let Some(mut current) = list.iter().find(|p| p.name == old_name).cloned() else {
        return Err(Error::MissingPackage(old_name.to_owned()));
    };
    if old_name == new_name {
        return Ok(());
    }
    if list.iter().any(|p| p.name == new_name) {
        return Err(Error::DuplicatePackage(new_name.to_owned()));
    }
    current.name = new_name.to_owned();
    packages.edit(old_name, &current).await?;
    if let Some(path) = live_queue_path.filter(|p| p.exists()) {
        let (store, _guard) = LiveQueueStore::open_exclusive(path).await?;
        store.rename_package(old_name, new_name).await?;
    }
    Ok(())
}

pub async fn set_package_priority_immediate(
    packages: &Packages,
    live_queue_path: Option<&Path>,
    names: &[String],
    priority: Priority,
) -> Result<usize> {
    if names.is_empty() {
        return Err(Error::EmptySelection);
    }
    let list = packages.list().await?;
    let assignments = packages.assignments().await?;
    let mut updated = 0usize;
    let mut affected_jobs = Vec::new();
    for name in names {
        let Some(mut current) = list.iter().find(|p| &p.name == name).cloned() else {
            return Err(Error::MissingPackage(name.clone()));
        };
        current.priority = priority.as_signed();
        packages.edit(name, &current).await?;
        for (job_id, pkg) in &assignments {
            if &pkg.name == name {
                affected_jobs.push(*job_id);
            }
        }
        updated += 1;
    }
    if let Some(path) = live_queue_path.filter(|p| p.exists()) {
        let (store, _guard) = LiveQueueStore::open_exclusive(path).await?;
        if !affected_jobs.is_empty() {
            store.set_job_priority(&affected_jobs, priority).await?;
        }
        for name in names {
            let _ = store
                .enqueue_command(&QueueCommand::SetPackagePriority {
                    package: name.clone(),
                    priority,
                })
                .await;
        }
    }
    Ok(updated)
}

pub async fn move_packages_order(
    packages: &Packages,
    live_queue_path: &Path,
    names: &[String],
    op: &PackageMoveOp,
) -> Result<()> {
    if names.is_empty() {
        return Err(Error::EmptySelection);
    }
    let list = packages.list().await?;
    let existing: HashSet<&str> = list.iter().map(|p| p.name.as_str()).collect();
    for name in names {
        if !existing.contains(name.as_str()) {
            return Err(Error::MissingPackage(name.clone()));
        }
    }
    let (store, _guard) = LiveQueueStore::open_exclusive(live_queue_path).await?;
    for pkg in &list {
        store.ensure_package(&pkg.name).await?;
    }
    store.move_packages(names, op).await?;
    Ok(())
}

pub async fn assign_jobs_to_package(
    packages: &Packages,
    live_queue_path: Option<&Path>,
    jobs: &[JobId],
    target: &str,
) -> Result<usize> {
    if jobs.is_empty() {
        return Err(Error::EmptySelection);
    }
    validate_package_name(target)?;
    let list = packages.list().await?;
    if !list.iter().any(|p| p.name == target) {
        return Err(Error::MissingPackage(target.to_owned()));
    }
    for id in jobs {
        packages.bind(*id, target).await?;
    }
    if let Some(path) = live_queue_path.filter(|p| p.exists()) {
        let (store, _guard) = LiveQueueStore::open_exclusive(path).await?;
        store.ensure_package(target).await?;
        store.move_jobs_to_package(jobs, target).await?;
    }
    Ok(jobs.len())
}

pub async fn merge_packages_now(
    packages: &Packages,
    live_queue_path: Option<&Path>,
    sources: &[String],
    target: &str,
) -> Result<usize> {
    if sources.is_empty() {
        return Err(Error::EmptySelection);
    }
    validate_package_name(target)?;
    let list = packages.list().await?;
    if !list.iter().any(|p| p.name == target) {
        return Err(Error::MissingPackage(target.to_owned()));
    }
    let assignments = packages.assignments().await?;
    let mut moved = 0usize;
    let mut distinct_sources = Vec::new();
    for source in sources {
        if source == target {
            continue;
        }
        if !list.iter().any(|p| &p.name == source) {
            return Err(Error::MissingPackage(source.clone()));
        }
        distinct_sources.push(source.clone());
    }
    for source in &distinct_sources {
        for (job_id, pkg) in &assignments {
            if &pkg.name == source {
                packages.bind(*job_id, target).await?;
                moved += 1;
            }
        }
        let _ = packages.remove(source).await;
    }
    if let Some(path) = live_queue_path.filter(|p| p.exists()) {
        let (store, _guard) = LiveQueueStore::open_exclusive(path).await?;
        store.ensure_package(target).await?;
        if !distinct_sources.is_empty() {
            store.merge_packages(&distinct_sources, target).await?;
        }
    }
    Ok(moved)
}

pub async fn split_package_now(
    packages: &Packages,
    live_queue_path: Option<&Path>,
    source: &str,
    jobs: &[JobId],
    new_name: &str,
) -> Result<usize> {
    if jobs.is_empty() {
        return Err(Error::EmptySelection);
    }
    validate_package_name(source)?;
    validate_package_name(new_name)?;
    let list = packages.list().await?;
    let Some(src) = list.iter().find(|p| p.name == source).cloned() else {
        return Err(Error::MissingPackage(source.to_owned()));
    };
    if list.iter().any(|p| p.name == new_name) {
        return Err(Error::DuplicatePackage(new_name.to_owned()));
    }
    packages
        .add(&Package {
            name: new_name.to_owned(),
            folder: src.folder,
            priority: src.priority,
        })
        .await?;
    for id in jobs {
        packages.bind(*id, new_name).await?;
    }
    if let Some(path) = live_queue_path.filter(|p| p.exists()) {
        let (store, _guard) = LiveQueueStore::open_exclusive(path).await?;
        store.ensure_package(source).await?;
        store.split_package(source, jobs, new_name).await?;
    }
    Ok(jobs.len())
}

pub async fn split_package_by_host(
    packages: &Packages,
    catalog: &Catalog,
    live_queue_path: Option<&Path>,
    source: &str,
) -> Result<Vec<String>> {
    validate_package_name(source)?;
    let list = packages.list().await?;
    let Some(src) = list.iter().find(|p| p.name == source).cloned() else {
        return Err(Error::MissingPackage(source.to_owned()));
    };
    let assignments = packages.assignments().await?;
    let jobs = catalog.list().await?;
    let mut by_host: BTreeMap<String, Vec<JobId>> = BTreeMap::new();
    for job in jobs {
        if assignments
            .get(&job.id)
            .is_some_and(|pkg| pkg.name == source)
        {
            let host = extract_host(&job.url);
            by_host.entry(host).or_default().push(job.id);
        }
    }
    if by_host.len() <= 1 {
        return Ok(Vec::new());
    }
    let mut existing: HashSet<String> = list.into_iter().map(|p| p.name).collect();
    let mut created = Vec::new();
    for (host, host_jobs) in by_host {
        let target = unique_split_name(source, &host, &mut existing);
        packages
            .add(&Package {
                name: target.clone(),
                folder: src.folder.clone(),
                priority: src.priority,
            })
            .await?;
        for id in &host_jobs {
            packages.bind(*id, &target).await?;
        }
        if let Some(path) = live_queue_path.filter(|p| p.exists()) {
            let (store, _guard) = LiveQueueStore::open_exclusive(path).await?;
            store.ensure_package(source).await?;
            store.split_package(source, &host_jobs, &target).await?;
        }
        created.push(target);
    }
    Ok(created)
}

fn extract_host(url: &str) -> String {
    let trimmed = url
        .split_once("://")
        .map_or(url, |(_, rest)| rest)
        .split('/')
        .next()
        .unwrap_or("unknown");
    let host = trimmed
        .rsplit_once('@')
        .map_or(trimmed, |(_, h)| h)
        .split(':')
        .next()
        .unwrap_or("unknown")
        .to_ascii_lowercase();
    if host.is_empty() {
        "unknown".to_owned()
    } else {
        host
    }
}

fn unique_split_name(source: &str, host: &str, existing: &mut HashSet<String>) -> String {
    let clean_host: String = host
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let base = format!("{source} - {clean_host}");
    if existing.insert(base.clone()) {
        return base;
    }
    let mut n = 2usize;
    loop {
        let candidate = format!("{base} ({n})");
        if existing.insert(candidate.clone()) {
            return candidate;
        }
        n += 1;
    }
}

pub(crate) fn validate_package_name(name: &str) -> Result<()> {
    if matches!(name, "" | "." | "..")
        || name.trim() != name
        || name.contains(['/', '\\'])
        || name.chars().any(char::is_control)
    {
        return Err(Error::InvalidName);
    }
    Ok(())
}
