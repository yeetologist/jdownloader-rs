use crate::{
    catalog::{Catalog, Job, State},
    checkpoint::JobId,
    monitor, space,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VolumeStatus {
    Ok,
    Tight,
    Insufficient,
    UnknownSize,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct VolumeOverview {
    pub volume_id: String,
    pub sample_path: PathBuf,
    pub available_bytes: u64,
    pub forced_free_bytes: u64,
    pub known_download_remaining_bytes: u64,
    pub already_staged_bytes: u64,
    pub unknown_size_jobs: usize,
    pub extraction_estimate_bytes: u64,
    pub active_reservation_bytes: u64,
    pub total_required_bytes: u64,
    pub projected_free_bytes: u64,
    pub shortage_bytes: u64,
    pub job_count: usize,
    pub extraction_count: usize,
    pub status: VolumeStatus,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DiskOverview {
    pub forced_free_bytes: u64,
    pub volumes: Vec<VolumeOverview>,
    pub total_unknown_size_jobs: usize,
    pub total_known_required_bytes: u64,
    pub total_extraction_estimate_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtractionDemand {
    pub archive_path: PathBuf,
    pub destination_dir: PathBuf,
    pub estimated_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActiveReservation {
    pub path: PathBuf,
    pub job_id: Option<JobId>,
    pub bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JobDemand {
    pub job_id: JobId,
    pub output: PathBuf,
    pub total_bytes: Option<u64>,
    pub staged_bytes: u64,
    pub staged_path: PathBuf,
    pub is_archive: bool,
}

struct VolumeAcc {
    volume_id: String,
    sample_path: PathBuf,
    available_bytes: u64,
    known_download_remaining_bytes: u64,
    already_staged_bytes: u64,
    unknown_size_jobs: usize,
    extraction_estimate_bytes: u64,
    active_reservation_bytes: u64,
    job_count: usize,
    extraction_count: usize,
}

pub fn summarize(
    jobs: &[JobDemand],
    extractions: &[ExtractionDemand],
    reservations: &[ActiveReservation],
    extract_enabled: bool,
) -> io::Result<DiskOverview> {
    summarize_with(
        jobs,
        extractions,
        reservations,
        extract_enabled,
        |p| fs4::available_space(p),
        device_key,
    )
}

pub fn summarize_with<F, D>(
    jobs: &[JobDemand],
    extractions: &[ExtractionDemand],
    reservations: &[ActiveReservation],
    extract_enabled: bool,
    free_space: F,
    dev_of: D,
) -> io::Result<DiskOverview>
where
    F: Fn(&Path) -> io::Result<u64>,
    D: Fn(&Path) -> io::Result<String>,
{
    let mut volumes: HashMap<String, VolumeAcc> = HashMap::new();
    let mut counted_jobs: HashSet<JobId> = HashSet::new();
    let mut counted_archives: HashSet<PathBuf> = HashSet::new();

    for job in jobs {
        counted_jobs.insert(job.job_id);
        let dest_dir = existing_ancestor(&job.output);
        let dest_dev = dev_of(&dest_dir)?;
        let stage_dir = existing_ancestor(&job.staged_path);
        let stage_dev = dev_of(&stage_dir).unwrap_or_else(|_| dest_dev.clone());
        let same_fs = dest_dev == stage_dev;

        let acc = ensure_volume(&mut volumes, &dest_dev, &dest_dir, &free_space)?;
        acc.job_count += 1;
        acc.already_staged_bytes = acc.already_staged_bytes.saturating_add(job.staged_bytes);

        match job.total_bytes {
            Some(total) => {
                let remaining = if same_fs {
                    total.saturating_sub(job.staged_bytes)
                } else {
                    total
                };
                acc.known_download_remaining_bytes =
                    acc.known_download_remaining_bytes.saturating_add(remaining);
                if !same_fs {
                    let stage_rem = total.saturating_sub(job.staged_bytes);
                    let stage_acc =
                        ensure_volume(&mut volumes, &stage_dev, &stage_dir, &free_space)?;
                    stage_acc.known_download_remaining_bytes = stage_acc
                        .known_download_remaining_bytes
                        .saturating_add(stage_rem);
                }
                if extract_enabled && job.is_archive && counted_archives.insert(job.output.clone())
                {
                    let est = estimate_archive_output(total);
                    let dest_acc = ensure_volume(&mut volumes, &dest_dev, &dest_dir, &free_space)?;
                    dest_acc.extraction_estimate_bytes =
                        dest_acc.extraction_estimate_bytes.saturating_add(est);
                    dest_acc.extraction_count += 1;
                }
            }
            None => {
                acc.unknown_size_jobs += 1;
            }
        }
    }

    for ext in extractions {
        if !counted_archives.insert(ext.archive_path.clone()) {
            continue;
        }
        let dir = existing_ancestor(&ext.destination_dir);
        let dev = dev_of(&dir)?;
        let acc = ensure_volume(&mut volumes, &dev, &dir, &free_space)?;
        acc.extraction_estimate_bytes = acc
            .extraction_estimate_bytes
            .saturating_add(ext.estimated_bytes);
        acc.extraction_count += 1;
    }

    for res in reservations {
        if let Some(id) = res.job_id
            && counted_jobs.contains(&id)
        {
            continue;
        }
        let dir = existing_ancestor(&res.path);
        let dev = dev_of(&dir)?;
        let acc = ensure_volume(&mut volumes, &dev, &dir, &free_space)?;
        acc.active_reservation_bytes = acc.active_reservation_bytes.saturating_add(res.bytes);
    }

    let mut list: Vec<VolumeOverview> = volumes.into_values().map(finalize_volume).collect();
    list.sort_by(|a, b| a.volume_id.cmp(&b.volume_id));

    let total_unknown_size_jobs = list.iter().map(|v| v.unknown_size_jobs).sum();
    let total_known_required_bytes = list
        .iter()
        .fold(0u64, |sum, v| sum.saturating_add(v.total_required_bytes));
    let total_extraction_estimate_bytes = list.iter().fold(0u64, |sum, v| {
        sum.saturating_add(v.extraction_estimate_bytes)
    });

    Ok(DiskOverview {
        forced_free_bytes: space::FORCED_FREE,
        volumes: list,
        total_unknown_size_jobs,
        total_known_required_bytes,
        total_extraction_estimate_bytes,
    })
}

pub async fn collect_from_state(
    root: &Path,
    catalog: &Catalog,
    extract_enabled: bool,
) -> io::Result<DiskOverview> {
    let jobs = catalog
        .list()
        .await
        .map_err(|e| io::Error::other(e.to_string()))?;
    let by_id = parse_monitor_sizes(&monitor::status(root).unwrap_or_default());

    let mut demands = Vec::new();
    for job in jobs {
        if !matches!(job.state, State::Queued | State::Running | State::Paused) {
            continue;
        }
        let stage_dir = root.join(job.id.0.to_string());
        let on_disk = if stage_dir.exists() {
            space::used(&stage_dir).unwrap_or(0)
        } else {
            0
        };
        let (total_bytes, done) = by_id.get(&job.id).copied().unwrap_or((None, 0));
        let staged_bytes = on_disk.max(done);
        demands.push(JobDemand {
            job_id: job.id,
            is_archive: looks_like_archive(&job.output),
            output: job.output,
            total_bytes,
            staged_bytes,
            staged_path: stage_dir,
        });
    }

    let extractions = extraction_demands(root).await?;
    if demands.is_empty() && extractions.is_empty() {
        let dir = existing_ancestor(root);
        let dev = device_key(&dir)?;
        let available = fs4::available_space(&dir)?;
        let vol = finalize_volume(VolumeAcc {
            volume_id: dev,
            sample_path: dir,
            available_bytes: available,
            known_download_remaining_bytes: 0,
            already_staged_bytes: 0,
            unknown_size_jobs: 0,
            extraction_estimate_bytes: 0,
            active_reservation_bytes: 0,
            job_count: 0,
            extraction_count: 0,
        });
        return Ok(DiskOverview {
            forced_free_bytes: space::FORCED_FREE,
            volumes: vec![vol],
            total_unknown_size_jobs: 0,
            total_known_required_bytes: space::FORCED_FREE,
            total_extraction_estimate_bytes: 0,
        });
    }

    summarize(&demands, &extractions, &[], extract_enabled)
}

pub const EXTRACTION_DB: &str = "extraction.db";

async fn extraction_demands(root: &Path) -> io::Result<Vec<ExtractionDemand>> {
    use crate::extraction::{Status, store::Store};
    let path = root.join(EXTRACTION_DB);
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let entries = Store::open(&path)
        .await
        .map_err(|e| io::Error::other(e.to_string()))?
        .list()
        .await
        .map_err(|e| io::Error::other(e.to_string()))?;
    let mut demands = Vec::new();
    for entry in entries {
        if !matches!(
            entry.status,
            Status::Waiting | Status::Queued | Status::Running | Status::Password
        ) {
            continue;
        }
        let destination_dir = entry
            .dest
            .clone()
            .or_else(|| entry.source.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| root.to_path_buf());
        let volumes =
            crate::archive::volumes(&entry.source).unwrap_or_else(|_| vec![entry.source.clone()]);
        let mut extracted = if entry.status == Status::Running {
            entry.processed
        } else {
            0
        };
        for volume in volumes {
            let Ok(meta) = std::fs::metadata(&volume) else {
                continue;
            };
            let estimate = estimate_archive_output(meta.len());
            let consumed = extracted.min(estimate);
            extracted -= consumed;
            demands.push(ExtractionDemand {
                archive_path: volume,
                destination_dir: destination_dir.clone(),
                estimated_bytes: estimate - consumed,
            });
        }
    }
    Ok(demands)
}

fn ensure_volume<'a, F>(
    volumes: &'a mut HashMap<String, VolumeAcc>,
    dev: &str,
    dir: &Path,
    free_space: &F,
) -> io::Result<&'a mut VolumeAcc>
where
    F: Fn(&Path) -> io::Result<u64>,
{
    if !volumes.contains_key(dev) {
        let available = free_space(dir)?;
        volumes.insert(
            dev.to_owned(),
            VolumeAcc {
                volume_id: dev.to_owned(),
                sample_path: dir.to_path_buf(),
                available_bytes: available,
                known_download_remaining_bytes: 0,
                already_staged_bytes: 0,
                unknown_size_jobs: 0,
                extraction_estimate_bytes: 0,
                active_reservation_bytes: 0,
                job_count: 0,
                extraction_count: 0,
            },
        );
    }
    volumes
        .get_mut(dev)
        .ok_or_else(|| io::Error::other("missing volume entry"))
}

fn finalize_volume(acc: VolumeAcc) -> VolumeOverview {
    let forced = space::FORCED_FREE;
    let total_required = acc
        .known_download_remaining_bytes
        .saturating_add(acc.extraction_estimate_bytes)
        .saturating_add(acc.active_reservation_bytes)
        .saturating_add(forced);
    let shortage = total_required.saturating_sub(acc.available_bytes);
    let projected = acc.available_bytes.saturating_sub(total_required);
    let status = if shortage > 0 {
        VolumeStatus::Insufficient
    } else if acc.unknown_size_jobs > 0 {
        VolumeStatus::UnknownSize
    } else if projected < forced.saturating_mul(2) {
        VolumeStatus::Tight
    } else {
        VolumeStatus::Ok
    };

    VolumeOverview {
        volume_id: acc.volume_id,
        sample_path: acc.sample_path,
        available_bytes: acc.available_bytes,
        forced_free_bytes: forced,
        known_download_remaining_bytes: acc.known_download_remaining_bytes,
        already_staged_bytes: acc.already_staged_bytes,
        unknown_size_jobs: acc.unknown_size_jobs,
        extraction_estimate_bytes: acc.extraction_estimate_bytes,
        active_reservation_bytes: acc.active_reservation_bytes,
        total_required_bytes: total_required,
        projected_free_bytes: projected,
        shortage_bytes: shortage,
        job_count: acc.job_count,
        extraction_count: acc.extraction_count,
        status,
    }
}

#[must_use]
pub fn estimate_archive_output(archive_bytes: u64) -> u64 {
    archive_bytes
}

#[must_use]
pub fn looks_like_archive(path: &Path) -> bool {
    if path.extension().is_some_and(|ext| {
        ext.eq_ignore_ascii_case("zip")
            || ext.eq_ignore_ascii_case("7z")
            || ext.eq_ignore_ascii_case("tar")
            || ext.eq_ignore_ascii_case("tgz")
    }) {
        return true;
    }
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let lc = name.to_ascii_lowercase();
    lc.ends_with(".tar.gz") || lc.ends_with(".zip.001") || lc.ends_with(".7z.001")
}

fn existing_ancestor(path: &Path) -> PathBuf {
    let mut cur = path.to_path_buf();
    while !cur.exists() {
        let Some(parent) = cur.parent() else {
            break;
        };
        if parent == cur {
            break;
        }
        cur = parent.to_path_buf();
    }
    if cur.is_file()
        && let Some(parent) = cur.parent()
    {
        return parent.to_path_buf();
    }
    cur
}

#[cfg(unix)]
fn device_key(dir: &Path) -> io::Result<String> {
    use std::os::unix::fs::MetadataExt;
    Ok(format!("dev:{}", std::fs::metadata(dir)?.dev()))
}

#[cfg(not(unix))]
fn device_key(dir: &Path) -> io::Result<String> {
    Ok(dir.canonicalize()?.components().next().map_or_else(
        || String::from("root"),
        |c| c.as_os_str().to_string_lossy().into_owned(),
    ))
}

#[allow(dead_code)]
fn _job_ref(_: &Job) {}

fn parse_monitor_sizes(status: &str) -> HashMap<JobId, (Option<u64>, u64)> {
    let mut out = HashMap::new();
    for line in status.lines() {
        let mut parts = line.split_whitespace();
        let Some(id) = parts.next().and_then(|s| s.parse::<u64>().ok()) else {
            continue;
        };
        let _state = parts.next();
        let Some(progress) = parts.next() else {
            continue;
        };
        if let Some((done, total)) = progress.split_once('/') {
            let done_val = done.parse::<u64>().unwrap_or(0);
            let total_val = if total == "?" {
                None
            } else {
                total.parse::<u64>().ok()
            };
            out.insert(JobId(id), (total_val, done_val));
        }
    }
    out
}
