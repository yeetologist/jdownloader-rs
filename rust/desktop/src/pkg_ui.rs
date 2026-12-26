pub mod linkgrabber;

use crate::model::Job;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const FILE_NAME: &str = "package-ui.json";
const SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct PackageNodeDto {
    pub name: String,
    pub folder: PathBuf,
    pub priority: i32,
    pub position: usize,
    pub jobs: Vec<u64>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct PackageTreeDto {
    pub version: u32,
    pub packages: Vec<PackageNodeDto>,
    pub unassigned: Vec<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DestinationPreviewEntryDto {
    pub package: String,
    pub job_id: u64,
    pub state: String,
    pub old_output: PathBuf,
    pub new_output: PathBuf,
    pub disposition: serde_json::Value,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct DestinationPreviewDto {
    pub target_folder: PathBuf,
    pub packages: Vec<String>,
    pub entries: Vec<DestinationPreviewEntryDto>,
    pub conflicts: usize,
    pub movable: usize,
    pub skipped_active: usize,
    pub skipped_paused: usize,
    pub skipped_terminal: usize,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PackageMetrics {
    pub total_jobs: usize,
    pub active_jobs: usize,
    pub queued_jobs: usize,
    pub paused_jobs: usize,
    pub completed_jobs: usize,
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub has_unknown_size: bool,
    pub speed_bps: u64,
    pub progress_permille: Option<u16>,
    pub eta_secs: Option<u64>,
}

#[must_use]
pub fn aggregate_jobs(jobs: &[&Job]) -> PackageMetrics {
    let mut metrics = PackageMetrics {
        total_jobs: jobs.len(),
        ..PackageMetrics::default()
    };
    let mut max_single_eta: u64 = 0;
    for job in jobs {
        match job.state.as_str() {
            "Running" => metrics.active_jobs += 1,
            "Queued" => metrics.queued_jobs += 1,
            "Paused" => metrics.paused_jobs += 1,
            "Completed" => metrics.completed_jobs += 1,
            _ => (),
        }
        metrics.done_bytes = metrics.done_bytes.saturating_add(job.done_bytes);
        if let Some(total) = job.total_bytes {
            metrics.total_bytes = metrics.total_bytes.saturating_add(total);
            if job.state == "Running" && job.speed_bps > 0 {
                let left = total.saturating_sub(job.done_bytes);
                max_single_eta = max_single_eta.max(left / job.speed_bps);
            }
        } else {
            metrics.has_unknown_size = true;
        }
        if job.state == "Running" {
            metrics.speed_bps = metrics.speed_bps.saturating_add(job.speed_bps);
        }
    }
    if metrics.total_jobs > 0 && metrics.completed_jobs == metrics.total_jobs {
        metrics.progress_permille = Some(1000);
    } else if metrics.total_bytes > 0 {
        let clamped = metrics.done_bytes.min(metrics.total_bytes);
        metrics.progress_permille =
            u16::try_from(u128::from(clamped) * 1000 / u128::from(metrics.total_bytes)).ok();
    } else {
        let known: Vec<u16> = jobs
            .iter()
            .filter_map(|job| {
                if job.state == "Completed" {
                    Some(1000)
                } else {
                    job.progress
                }
            })
            .collect();
        if !known.is_empty() {
            let sum: u32 = known.iter().map(|&v| u32::from(v)).sum();
            let count = u32::try_from(known.len()).unwrap_or(u32::MAX);
            metrics.progress_permille = u16::try_from(sum / count).ok();
        }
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

#[must_use]
pub fn format_speed(bps: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * 1024;
    if bps == 0 {
        return "--".to_owned();
    }
    if bps >= MIB {
        let whole = bps / MIB;
        let tenths = (bps % MIB) * 10 / MIB;
        format!("{whole}.{tenths} MiB/s")
    } else if bps >= KIB {
        let whole = bps / KIB;
        let tenths = (bps % KIB) * 10 / KIB;
        format!("{whole}.{tenths} KiB/s")
    } else {
        format!("{bps} B/s")
    }
}

#[must_use]
pub fn format_eta(eta_secs: Option<u64>) -> String {
    let Some(secs) = eta_secs else {
        return "--".to_owned();
    };
    let hours = secs / 3600;
    let mins = (secs % 3600) / 60;
    let rem = secs % 60;
    if hours > 0 {
        format!("{hours:02}:{mins:02}:{rem:02}")
    } else {
        format!("{mins:02}:{rem:02}")
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct PersistedUiState {
    pub version: u32,
    pub downloads_collapsed: BTreeSet<String>,
    pub linkgrabber_collapsed: BTreeSet<String>,
    pub linkgrabber: linkgrabber::PersistedLinkPackages,
}

impl PersistedUiState {
    #[must_use]
    pub fn load(state_dir: &Path) -> Self {
        let path = state_dir.join(FILE_NAME);
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self::fresh();
        };
        let Ok(parsed) = serde_json::from_str::<Self>(&raw) else {
            return Self::fresh();
        };
        if parsed.version != SCHEMA_VERSION {
            return Self::fresh();
        }
        parsed
    }

    pub fn save(&self, state_dir: &Path) -> Result<(), String> {
        fs::create_dir_all(state_dir).map_err(|e| e.to_string())?;
        let mut to_write = self.clone();
        to_write.version = SCHEMA_VERSION;
        let bytes = serde_json::to_vec_pretty(&to_write).map_err(|e| e.to_string())?;
        let mut temp = tempfile::NamedTempFile::new_in(state_dir).map_err(|e| e.to_string())?;
        temp.write_all(&bytes).map_err(|e| e.to_string())?;
        temp.as_file().sync_all().map_err(|e| e.to_string())?;
        temp.persist(state_dir.join(FILE_NAME))
            .map_err(|e| e.error.to_string())?;
        Ok(())
    }

    #[must_use]
    fn fresh() -> Self {
        Self {
            version: SCHEMA_VERSION,
            downloads_collapsed: BTreeSet::new(),
            linkgrabber_collapsed: BTreeSet::new(),
            linkgrabber: linkgrabber::PersistedLinkPackages::default(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DragItem {
    Package(String),
    Jobs(Vec<u64>),
    Links(Vec<u64>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InlineRename {
    pub original: String,
    pub draft: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PackageConfirm {
    Cancel(Vec<String>),
    DeletePackageOnly(Vec<String>),
    DeletePackageAndJobs(Vec<String>),
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct BulkDestinationDraft {
    pub packages: Vec<String>,
    pub folder: String,
    pub migrate_paused: bool,
    pub pause_active: bool,
    pub preview: Option<DestinationPreviewDto>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct PackageIndex {
    pub by_job: BTreeMap<u64, String>,
    pub order: BTreeMap<String, usize>,
    pub meta: BTreeMap<String, PackageNodeDto>,
}

impl PackageIndex {
    #[must_use]
    pub fn from_tree(nodes: &[PackageNodeDto]) -> Self {
        let mut index = Self::default();
        for (pos, node) in nodes.iter().enumerate() {
            index.order.insert(node.name.clone(), pos);
            index.meta.insert(node.name.clone(), node.clone());
            for &id in &node.jobs {
                index.by_job.insert(id, node.name.clone());
            }
        }
        index
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn persisted_ui_state_roundtrips_collapse_and_linkgrabber_packages() {
        let dir = tempdir().unwrap();
        let mut state = PersistedUiState::load(dir.path());
        state.downloads_collapsed.insert("PackA".into());
        state.linkgrabber_collapsed.insert("host.example".into());
        state.linkgrabber.meta.insert(
            "Custom".into(),
            linkgrabber::LinkPackageMeta {
                folder: "/tmp/custom".into(),
                priority: 2,
            },
        );
        state.save(dir.path()).unwrap();

        let loaded = PersistedUiState::load(dir.path());
        assert!(loaded.downloads_collapsed.contains("PackA"));
        assert!(loaded.linkgrabber_collapsed.contains("host.example"));
        assert_eq!(loaded.linkgrabber.meta["Custom"].priority, 2);
    }

    #[test]
    fn aggregate_jobs_computes_speed_progress_and_eta() {
        let j1 = Job {
            id: 1,
            name: "/tmp/a.bin".into(),
            state: "Running".into(),
            detail: String::new(),
            progress: Some(500),
            done_bytes: 500,
            total_bytes: Some(1_000),
            speed_bps: 100,
        };
        let j2 = Job {
            id: 2,
            name: "/tmp/b.bin".into(),
            state: "Queued".into(),
            detail: String::new(),
            progress: None,
            done_bytes: 0,
            total_bytes: Some(1_000),
            speed_bps: 0,
        };
        let metrics = aggregate_jobs(&[&j1, &j2]);
        assert_eq!(metrics.speed_bps, 100);
        assert_eq!(metrics.progress_permille, Some(250));
        assert_eq!(metrics.eta_secs, Some(15));
        assert_eq!(format_speed(1_572_864), "1.5 MiB/s");
        assert_eq!(format_eta(metrics.eta_secs), "00:15");
    }
}
