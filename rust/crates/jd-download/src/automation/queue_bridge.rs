use crate::automation::adapters::WorkState;
use crate::automation::model::{AutomationEvent, EventPayload, FailureKind, TriggerKind};
use crate::catalog::{Job, State};
use crate::checkpoint::JobId;
use crate::events::{Event as BusEvent, Kind as BusKind};
use crate::packages::Package;
use crate::space::Shortage;
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[must_use]
pub fn event_from_bus_event(
    event: BusEvent,
    job: Option<&Job>,
    package: Option<&Package>,
    occurred_at_unix_secs: u64,
) -> Option<AutomationEvent> {
    let trigger = match event.kind {
        BusKind::Finished => TriggerKind::FileCompleted,
        BusKind::Failed(_) => TriggerKind::TransferFailed,
        _ => return None,
    };
    let failure_kind = match event.kind {
        BusKind::Failed(reason) => Some(FailureKind::from(reason)),
        _ => None,
    };
    let file_path = job.map(|j| j.output.clone());
    let filename = file_path
        .as_deref()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        .map(str::to_owned);
    let host = job.and_then(|j| extract_host(&j.url));
    let payload = EventPayload {
        job_id: Some(event.job.0),
        file_path,
        filename,
        package_name: package.map(|p| p.name.clone()),
        host,
        size_bytes: event.total.or(Some(event.position)),
        failure_kind,
        available_bytes: None,
        needed_bytes: None,
        media_kind: None,
        all_verified_success: matches!(event.kind, BusKind::Finished),
    };
    Some(AutomationEvent {
        trigger,
        dedup_key: format!("bus:{}:{}:{}", event.job.0, event.attempt, event.sequence),
        occurred_at_unix_secs,
        recursion_depth: 0,
        payload,
    })
}

#[must_use]
pub fn low_disk_event(
    path: &Path,
    shortage: Shortage,
    occurred_at_unix_secs: u64,
) -> AutomationEvent {
    AutomationEvent {
        trigger: TriggerKind::LowDiskSpace,
        dedup_key: format!(
            "low_disk:{}:{}:{}",
            path.display(),
            shortage.needed,
            shortage.available
        ),
        occurred_at_unix_secs,
        recursion_depth: 0,
        payload: EventPayload {
            file_path: Some(path.to_path_buf()),
            available_bytes: Some(shortage.available),
            needed_bytes: Some(shortage.needed),
            ..EventPayload::default()
        },
    }
}

#[must_use]
pub fn work_state_from_catalog(
    jobs: &[Job],
    completed_in_run: u64,
    failed_in_run: u64,
    active_extractions: u64,
    active_conversions: u64,
) -> WorkState {
    let pending_jobs = jobs
        .iter()
        .filter(|j| matches!(j.state, State::Queued | State::Paused))
        .count() as u64;
    let running_jobs = jobs.iter().filter(|j| j.state == State::Running).count() as u64;
    let all_verified_success = completed_in_run > 0
        && failed_in_run == 0
        && pending_jobs == 0
        && running_jobs == 0
        && active_extractions == 0
        && active_conversions == 0;
    WorkState {
        pending_jobs,
        running_jobs,
        completed_jobs_in_run: completed_in_run,
        failed_jobs_in_run: failed_in_run,
        active_extractions,
        active_conversions,
        all_verified_success,
    }
}

#[derive(Debug, Default)]
pub struct QueueAutomationTracker {
    package_members: HashMap<String, HashSet<JobId>>,
    completed_members: HashMap<String, HashSet<JobId>>,
    failed_members: HashMap<String, HashSet<JobId>>,
    completed_in_run: u64,
    failed_in_run: u64,
}

impl QueueAutomationTracker {
    pub fn register_job(&mut self, job_id: JobId, package_name: Option<&str>) {
        if let Some(pkg) = package_name {
            self.package_members
                .entry(pkg.to_owned())
                .or_default()
                .insert(job_id);
        }
    }

    pub fn record_outcome(
        &mut self,
        job: &Job,
        package_name: Option<&str>,
        state: State,
        failure_kind: Option<FailureKind>,
        occurred_at_unix_secs: u64,
    ) -> Vec<AutomationEvent> {
        let mut events = Vec::new();
        let filename = job
            .output
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_owned);
        let size_bytes = job.output.metadata().ok().map(|m| m.len());
        let host = extract_host(&job.url);

        if state == State::Completed {
            self.completed_in_run = self.completed_in_run.saturating_add(1);
            events.push(AutomationEvent {
                trigger: TriggerKind::FileCompleted,
                dedup_key: format!("job:completed:{}", job.id.0),
                occurred_at_unix_secs,
                recursion_depth: 0,
                payload: EventPayload {
                    job_id: Some(job.id.0),
                    file_path: Some(job.output.clone()),
                    filename,
                    package_name: package_name.map(str::to_owned),
                    host: host.clone(),
                    size_bytes,
                    all_verified_success: true,
                    ..EventPayload::default()
                },
            });
            if let Some(pkg) = package_name {
                self.completed_members
                    .entry(pkg.to_owned())
                    .or_default()
                    .insert(job.id);
                if self.is_package_verified_complete(pkg) {
                    events.push(AutomationEvent {
                        trigger: TriggerKind::PackageCompleted,
                        dedup_key: format!("package:completed:{pkg}"),
                        occurred_at_unix_secs,
                        recursion_depth: 0,
                        payload: EventPayload {
                            package_name: Some(pkg.to_owned()),
                            host,
                            all_verified_success: true,
                            ..EventPayload::default()
                        },
                    });
                }
            }
        } else if state == State::Failed {
            self.failed_in_run = self.failed_in_run.saturating_add(1);
            if let Some(pkg) = package_name {
                self.failed_members
                    .entry(pkg.to_owned())
                    .or_default()
                    .insert(job.id);
            }
            events.push(AutomationEvent {
                trigger: TriggerKind::TransferFailed,
                dedup_key: format!("job:failed:{}", job.id.0),
                occurred_at_unix_secs,
                recursion_depth: 0,
                payload: EventPayload {
                    job_id: Some(job.id.0),
                    file_path: Some(job.output.clone()),
                    filename,
                    package_name: package_name.map(str::to_owned),
                    host,
                    failure_kind: failure_kind.or(Some(FailureKind::Transfer)),
                    all_verified_success: false,
                    ..EventPayload::default()
                },
            });
        }
        events
    }

    #[must_use]
    pub fn all_work_done_event(
        &self,
        run_id: &str,
        work_state: WorkState,
        occurred_at_unix_secs: u64,
    ) -> Option<AutomationEvent> {
        if work_state.pending_jobs > 0 || work_state.running_jobs > 0 {
            return None;
        }
        if work_state.completed_jobs_in_run == 0 && work_state.failed_jobs_in_run == 0 {
            return None;
        }
        Some(AutomationEvent {
            trigger: TriggerKind::AllWorkDone,
            dedup_key: format!("all_work_done:{run_id}"),
            occurred_at_unix_secs,
            recursion_depth: 0,
            payload: EventPayload {
                all_verified_success: work_state.all_verified_success,
                ..EventPayload::default()
            },
        })
    }

    #[must_use]
    pub const fn completed_in_run(&self) -> u64 {
        self.completed_in_run
    }

    #[must_use]
    pub const fn failed_in_run(&self) -> u64 {
        self.failed_in_run
    }

    fn is_package_verified_complete(&self, pkg: &str) -> bool {
        let Some(members) = self.package_members.get(pkg) else {
            return false;
        };
        if members.is_empty() {
            return false;
        }
        let has_failure = self
            .failed_members
            .get(pkg)
            .is_some_and(|failed| !failed.is_empty());
        if has_failure {
            return false;
        }
        let completed = self.completed_members.get(pkg);
        completed.is_some_and(|done| members.is_subset(done))
    }
}

fn extract_host(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split('/').next()?;
    let host_port = authority.rsplit('@').next()?;
    let host = host_port.split(':').next()?;
    if host.is_empty() {
        None
    } else {
        Some(host.trim_end_matches('.').to_ascii_lowercase())
    }
}
