use crate::{Error, diagnostics};
use jd_download::{
    catalog::{Catalog, Job, State},
    checkpoint::JobId,
    insights::{
        Provider, disk,
        history::{
            HistoryFilter, HistoryRecord, HistoryStore, IntegrityStatus, RecordState,
            RetentionMode, RetentionPolicy, now_ms,
        },
        identity::extract_provider_id,
        profiles::{HostPolicy, ProfileStore, SpeedProfile},
        sanitize_url,
        troubleshoot::{self, DiagnosticEntry},
    },
    packages::Packages,
    throttle,
};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};
use url::Url;

pub fn record_finished(root: &Path, job: &Job, state: State) {
    let Some(rec_state) = RecordState::from_catalog(state) else {
        return;
    };
    let root_buf = root.to_path_buf();
    let job_clone = job.clone();
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return;
    };
    let _ = rt.block_on(async move {
        let store = HistoryStore::open(&root_buf).await.ok()?;
        let pkg = match Packages::open(&root_buf.join("packages.db")).await {
            Ok(p) => p
                .assignments()
                .await
                .ok()
                .and_then(|m| m.get(&job_clone.id).map(|pkg| pkg.name.clone())),
            Err(_) => None,
        };
        let size_bytes = fs::symlink_metadata(&job_clone.output)
            .ok()
            .filter(fs::Metadata::is_file)
            .map(|m| m.len());
        let digest = job_clone.digest.as_ref().map(ToString::to_string);
        let integrity = match (rec_state, digest.is_some()) {
            (RecordState::Completed, true) => IntegrityStatus::VerifiedSha256,
            (RecordState::Completed, false) => IntegrityStatus::Unverified,
            (RecordState::Failed, _) => IntegrityStatus::Failed,
            (RecordState::Cancelled, _) => IntegrityStatus::Unknown,
        };
        let filename = job_clone
            .output
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown")
            .to_owned();
        let rec = HistoryRecord {
            id: 0,
            job_id: job_clone.id.0,
            state: rec_state,
            completed_at_ms: now_ms(),
            provider: Provider::classify(&job_clone.url),
            package: pkg,
            filename,
            destination: job_clone.output,
            sanitized_source: sanitize_url(&job_clone.url),
            size_bytes,
            integrity,
            digest,
            provider_id: extract_provider_id(&job_clone.url),
        };
        store.upsert(&rec).await.ok()
    });
}

pub async fn history_cmd(root: &Path, raw: &[OsString]) -> Result<(), Error> {
    let args: Vec<String> = raw
        .iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    if args.is_empty() {
        let catalog = Catalog::open(&root.join("catalog.db")).await?;
        return crate::history::list(&catalog).await;
    }
    match args[0].as_str() {
        "policy" => history_policy(root, &args[1..]),
        "prune" => history_prune(root).await,
        "redownload" => history_redownload(root, &args[1..]).await,
        _ => history_query(root, &args).await,
    }
}

fn parse_history_args(args: &[String]) -> Result<(HistoryFilter, bool, bool), Error> {
    let mut json = false;
    let mut check_presence = false;
    let mut filter = HistoryFilter::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json = true,
            "--check-presence" => check_presence = true,
            "--missing" => {
                filter.missing_only = true;
                check_presence = true;
            }
            "--duplicates" => filter.duplicates_only = true,
            "--query" => {
                i += 1;
                filter.query = Some(arg_val(args, i)?);
            }
            "--provider" => {
                i += 1;
                filter.provider = Some(Provider::parse(&arg_val(args, i)?).ok_or(Error::Usage)?);
            }
            "--package" => {
                i += 1;
                filter.package = Some(arg_val(args, i)?);
            }
            "--filename" => {
                i += 1;
                filter.filename = Some(arg_val(args, i)?);
            }
            "--integrity" => {
                i += 1;
                filter.integrity =
                    Some(IntegrityStatus::parse(&arg_val(args, i)?).ok_or(Error::Usage)?);
            }
            "--destination" => {
                i += 1;
                filter.destination = Some(arg_val(args, i)?);
            }
            "--source" => {
                i += 1;
                filter.source = Some(arg_val(args, i)?);
            }
            "--state" => {
                i += 1;
                filter.state = Some(RecordState::parse(&arg_val(args, i)?).ok_or(Error::Usage)?);
            }
            "--min-size" => {
                i += 1;
                filter.min_size = Some(arg_u64(args, i)?);
            }
            "--max-size" => {
                i += 1;
                filter.max_size = Some(arg_u64(args, i)?);
            }
            "--from-ms" => {
                i += 1;
                filter.date_from_ms = Some(arg_u64(args, i)?);
            }
            "--to-ms" => {
                i += 1;
                filter.date_to_ms = Some(arg_u64(args, i)?);
            }
            "--offset" => {
                i += 1;
                filter.offset = arg_usize(args, i)?;
            }
            "--limit" => {
                i += 1;
                filter.limit = Some(arg_usize(args, i)?);
            }
            _ => return Err(Error::Usage),
        }
        i += 1;
    }
    Ok((filter, json, check_presence))
}

async fn history_query(root: &Path, args: &[String]) -> Result<(), Error> {
    let (filter, json, check_presence) = parse_history_args(args)?;
    let catalog = Catalog::open(&root.join("catalog.db")).await?;
    let packages = Packages::open(&root.join("packages.db")).await.ok();
    let store = HistoryStore::open(root).await?;
    let _ = store.backfill(&catalog, packages.as_ref()).await?;
    let result = store.query(&filter, check_presence).await?;

    if json {
        println!(
            "{}",
            serde_json::to_string(&result).map_err(|e| std::io::Error::other(e.to_string()))?
        );
    } else {
        for item in &result.items {
            println!(
                "{} {:?} {} {} {:?}",
                item.record.job_id,
                item.record.state,
                item.record.provider.as_str(),
                item.record.destination.display(),
                item.presence
            );
        }
    }
    Ok(())
}

fn history_policy(root: &Path, args: &[String]) -> Result<(), Error> {
    let mut policy = RetentionPolicy::load(root)?;
    let mut json = false;
    let mut changed = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json = true,
            "--mode" => {
                i += 1;
                policy.mode = match arg_val(args, i)?.as_str() {
                    "keep-all" => RetentionMode::KeepAll,
                    "max-entries" => RetentionMode::MaxEntries,
                    "max-age-days" => RetentionMode::MaxAgeDays,
                    _ => return Err(Error::Usage),
                };
                changed = true;
            }
            "--max-entries" => {
                i += 1;
                policy.max_entries = Some(arg_usize(args, i)?);
                changed = true;
            }
            "--max-age-days" => {
                i += 1;
                let days = u32::try_from(arg_u64(args, i)?).map_err(|_| Error::Usage)?;
                policy.max_age_days = Some(days);
                changed = true;
            }
            "--completed-only" => {
                policy.completed_only = true;
                changed = true;
            }
            "--all-states" => {
                policy.completed_only = false;
                changed = true;
            }
            _ => return Err(Error::Usage),
        }
        i += 1;
    }
    if changed {
        policy.save(root)?;
    }
    if json {
        println!(
            "{}",
            serde_json::to_string(&policy).map_err(|e| std::io::Error::other(e.to_string()))?
        );
    } else {
        println!(
            "mode={:?} max_entries={:?} max_age_days={:?} completed_only={}",
            policy.mode, policy.max_entries, policy.max_age_days, policy.completed_only
        );
    }
    Ok(())
}

async fn history_prune(root: &Path) -> Result<(), Error> {
    let policy = RetentionPolicy::load(root)?;
    let store = HistoryStore::open(root).await?;
    let removed = store.apply_retention(&policy, now_ms()).await?;
    println!("pruned {removed}");
    Ok(())
}

async fn history_redownload(root: &Path, args: &[String]) -> Result<(), Error> {
    let id = args
        .first()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&n| n > 0)
        .ok_or(Error::Usage)?;
    let catalog = Catalog::open(&root.join("catalog.db")).await?;
    let packages = Packages::open(&root.join("packages.db")).await.ok();
    let store = HistoryStore::open(root).await?;
    let _ = store.backfill(&catalog, packages.as_ref()).await?;
    let all = store.list_all().await?;
    let rec = all
        .into_iter()
        .find(|r| r.job_id == id)
        .ok_or(jd_download::catalog::Error::Stale)?;
    let url = Url::parse(&rec.sanitized_source).map_err(|_| Error::Usage)?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Error::Usage);
    }
    let reserved: std::collections::HashSet<PathBuf> = catalog
        .list()
        .await?
        .into_iter()
        .map(|j| j.output)
        .collect();
    let output = unique_redownload_path(&rec.destination, &reserved);
    let digest = rec.digest.as_deref().and_then(|d| d.parse().ok());
    let new_job = catalog.add(url.as_str(), &output, digest).await?;
    if let (Some(pkgs), Some(pkg_name)) = (packages.as_ref(), rec.package.as_deref()) {
        let _ = pkgs.bind(new_job.id, pkg_name).await;
    }
    println!("{} Queued {}", new_job.id.0, output.display());
    Ok(())
}

fn unique_redownload_path(
    original: &Path,
    reserved: &std::collections::HashSet<PathBuf>,
) -> PathBuf {
    if !original.exists() && !reserved.contains(original) {
        return original.to_path_buf();
    }
    let parent = original.parent().unwrap_or_else(|| Path::new("."));
    let stem = original
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("download");
    let ext = original.extension().and_then(|s| s.to_str());
    for n in 1..=9999u32 {
        let name = match ext {
            Some(e) => format!("{stem} ({n}).{e}"),
            None => format!("{stem} ({n})"),
        };
        let candidate = parent.join(name);
        if !candidate.exists() && !reserved.contains(&candidate) {
            return candidate;
        }
    }
    original.to_path_buf()
}

pub fn profile_cmd(root: &Path, raw: &[OsString]) -> Result<(), Error> {
    let args: Vec<String> = raw
        .iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    let Some(sub) = args.first().map(String::as_str) else {
        return Err(Error::Usage);
    };
    match sub {
        "list" => profile_list(root, &args[1..]),
        "show" => profile_show(root, &args[1..]),
        "save" => profile_save(root, &args[1..]),
        "host" => profile_host(root, &args[1..]),
        "activate" => profile_activate(root, &args[1..]),
        "deactivate" => profile_deactivate(root),
        "remove" => profile_remove(root, &args[1..]),
        "resolve" => profile_resolve(root, &args[1..]),
        _ => Err(Error::Usage),
    }
}

fn profile_list(root: &Path, args: &[String]) -> Result<(), Error> {
    let store = ProfileStore::load(root)?;
    if args.iter().any(|a| a == "--json") {
        println!(
            "{}",
            serde_json::to_string(&store).map_err(|e| std::io::Error::other(e.to_string()))?
        );
        return Ok(());
    }
    for p in &store.profiles {
        let marker = if store.active.as_deref() == Some(p.name.as_str()) {
            "*"
        } else {
            " "
        };
        println!(
            "{marker} {} speed={:?} jobs={:?} per_host={:?} conn={:?} hosts={}",
            p.name,
            p.global_speed_bps,
            p.max_jobs,
            p.max_per_host,
            p.max_connections,
            p.host_policies.len()
        );
    }
    Ok(())
}

fn profile_show(root: &Path, args: &[String]) -> Result<(), Error> {
    let name = args.first().ok_or(Error::Usage)?;
    let store = ProfileStore::load(root)?;
    let profile = store
        .find(name)
        .ok_or_else(|| jd_download::insights::profiles::Error::NotFound(name.clone()))?;
    println!(
        "{}",
        serde_json::to_string_pretty(profile).map_err(|e| std::io::Error::other(e.to_string()))?
    );
    Ok(())
}

fn profile_save(root: &Path, args: &[String]) -> Result<(), Error> {
    let name = args.first().ok_or(Error::Usage)?.clone();
    let mut store = ProfileStore::load(root)?;
    let mut profile = store.find(&name).cloned().unwrap_or_else(|| SpeedProfile {
        name: name.clone(),
        global_speed_bps: None,
        max_jobs: None,
        max_per_host: None,
        max_connections: None,
        host_policies: Vec::new(),
    });
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--speed" => {
                i += 1;
                let rate = throttle::parse(&arg_val(args, i)?).map_err(|_| Error::Usage)?;
                profile.global_speed_bps = if rate == 0 { None } else { Some(rate) };
            }
            "--jobs" => {
                i += 1;
                profile.max_jobs = Some(arg_usize(args, i)?);
            }
            "--per-host" => {
                i += 1;
                profile.max_per_host = Some(arg_usize(args, i)?);
            }
            "--connections" => {
                i += 1;
                profile.max_connections = Some(arg_usize(args, i)?);
            }
            _ => return Err(Error::Usage),
        }
        i += 1;
    }
    store.upsert(profile)?;
    store.save(root)?;
    println!("saved {name}");
    Ok(())
}

fn profile_host(root: &Path, args: &[String]) -> Result<(), Error> {
    if args.len() < 2 {
        return Err(Error::Usage);
    }
    let name = &args[0];
    let host_pattern = args[1].clone();
    let mut store = ProfileStore::load(root)?;
    let mut policy = HostPolicy {
        host_pattern,
        enabled: true,
        speed_bps: None,
        max_simultaneous: None,
        max_connections: None,
    };
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--speed" => {
                i += 1;
                let rate = throttle::parse(&arg_val(args, i)?).map_err(|_| Error::Usage)?;
                policy.speed_bps = if rate == 0 { None } else { Some(rate) };
            }
            "--per-host" => {
                i += 1;
                policy.max_simultaneous = Some(arg_usize(args, i)?);
            }
            "--connections" => {
                i += 1;
                policy.max_connections = Some(arg_usize(args, i)?);
            }
            "--disable" => policy.enabled = false,
            "--enable" => policy.enabled = true,
            _ => return Err(Error::Usage),
        }
        i += 1;
    }
    store.upsert_host_policy(name, policy)?;
    store.save(root)?;
    println!("updated {name}");
    Ok(())
}

fn profile_activate(root: &Path, args: &[String]) -> Result<(), Error> {
    let name = args.first().ok_or(Error::Usage)?;
    let mut store = ProfileStore::load(root)?;
    let speed = store.activate(name)?.global_speed_bps.unwrap_or(0);
    store.save(root)?;
    throttle::set(root, None, speed)?;
    println!("activated {name}");
    Ok(())
}

fn profile_deactivate(root: &Path) -> Result<(), Error> {
    let mut store = ProfileStore::load(root)?;
    store.deactivate();
    store.save(root)?;
    throttle::set(root, None, 0)?;
    println!("deactivated");
    Ok(())
}

fn profile_remove(root: &Path, args: &[String]) -> Result<(), Error> {
    let name = args.first().ok_or(Error::Usage)?;
    let mut store = ProfileStore::load(root)?;
    let was_active = store.active.as_deref() == Some(name.as_str());
    store.remove(name)?;
    store.save(root)?;
    if was_active {
        throttle::set(root, None, 0)?;
    }
    println!("removed {name}");
    Ok(())
}

fn profile_resolve(root: &Path, args: &[String]) -> Result<(), Error> {
    let url = args.first().ok_or(Error::Usage)?;
    let store = ProfileStore::load(root)?;
    let effective = store.resolve_for_url(url, 3, 1, 1);
    if args.iter().any(|a| a == "--json") {
        println!(
            "{}",
            serde_json::to_string(&effective).map_err(|e| std::io::Error::other(e.to_string()))?
        );
    } else {
        println!(
            "profile={:?} provider={} speed={:?} jobs={} per_host={} connections={} clamped={}",
            effective.profile_name,
            effective.provider.as_str(),
            effective.effective_speed_bps,
            effective.effective_jobs,
            effective.effective_per_host,
            effective.effective_connections,
            effective.clamped_by_provider
        );
    }
    Ok(())
}

pub async fn disk_cmd(root: &Path, raw: &[OsString]) -> Result<(), Error> {
    let args: Vec<String> = raw
        .iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    let json = args.iter().any(|a| a == "--json");
    let extract_enabled = read_extract_setting(root);
    let catalog = Catalog::open(&root.join("catalog.db")).await?;
    let overview = disk::collect_from_state(root, &catalog, extract_enabled).await?;
    if json {
        println!(
            "{}",
            serde_json::to_string(&overview).map_err(|e| std::io::Error::other(e.to_string()))?
        );
    } else {
        for v in &overview.volumes {
            println!(
                "{} status={:?} avail={} req={} dl_rem={} extract_est={} unknown_jobs={}",
                v.volume_id,
                v.status,
                v.available_bytes,
                v.total_required_bytes,
                v.known_download_remaining_bytes,
                v.extraction_estimate_bytes,
                v.unknown_size_jobs
            );
        }
    }
    Ok(())
}

pub async fn troubleshoot_cmd(root: &Path, raw: &[OsString]) -> Result<(), Error> {
    let args: Vec<String> = raw
        .iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    let mut json = false;
    let mut export = false;
    let mut filter_job: Option<u64> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json = true,
            "--export" => export = true,
            "--job" => {
                i += 1;
                filter_job = Some(arg_u64(&args, i)?);
            }
            _ => return Err(Error::Usage),
        }
        i += 1;
    }

    let catalog = Catalog::open(&root.join("catalog.db")).await?;
    let mut jobs = catalog.list().await?;
    if let Some(id) = filter_job {
        jobs.retain(|j| j.id.0 == id);
    }
    let diag_entries = read_diagnostics(root, filter_job);
    let waits = troubleshoot::load_waits(root)?;
    let summary = troubleshoot::build_summary(&jobs, &diag_entries, &waits, now_ms());
    let attention_summary = crate::attention::summary(root).unwrap_or_default();

    if export {
        print!("{}", troubleshoot::export_sanitized(&summary));
        if attention_summary.pending > 0 || attention_summary.expired > 0 {
            println!(
                "Needs attention: pending={} (downloads={}, links={}), expired={}",
                attention_summary.pending,
                attention_summary.downloads,
                attention_summary.links,
                attention_summary.expired
            );
        }
    } else if json {
        let mut value =
            serde_json::to_value(&summary).map_err(|e| std::io::Error::other(e.to_string()))?;
        if let Some(obj) = value.as_object_mut() {
            obj.insert(
                "attention".to_owned(),
                serde_json::to_value(&attention_summary)
                    .map_err(|e| std::io::Error::other(e.to_string()))?,
            );
        }
        println!(
            "{}",
            serde_json::to_string(&value).map_err(|e| std::io::Error::other(e.to_string()))?
        );
    } else {
        for item in &summary.items {
            println!(
                "#{} {:?} {} {} {}",
                item.job_id,
                item.engine_status,
                item.category,
                item.cooldown_remaining_secs
                    .map_or_else(|| String::from("-"), |s| format!("{s}s")),
                item.meaningful_cause
            );
        }
    }
    Ok(())
}

pub fn apply_active_profile_limits(
    root: &Path,
    jobs: usize,
    per_host: usize,
    connections: usize,
) -> (usize, usize, usize) {
    let Ok(store) = ProfileStore::load(root) else {
        return (jobs, per_host, connections);
    };
    let Some(profile) = store.active_profile() else {
        return (jobs, per_host, connections);
    };
    let eff_jobs = profile
        .max_jobs
        .unwrap_or(jobs)
        .clamp(1, jd_download::insights::profiles::HARD_MAX_DOWNLOADS);
    let eff_per_host = profile.max_per_host.unwrap_or(per_host).clamp(1, eff_jobs);
    let eff_conn = profile
        .max_connections
        .unwrap_or(connections)
        .clamp(1, jd_download::insights::profiles::HARD_MAX_CHUNKS_DIRECT);
    if let Some(speed) = profile.global_speed_bps.filter(|&v| v > 0) {
        let _ = throttle::set(root, None, speed);
    }
    (eff_jobs, eff_per_host, eff_conn)
}

pub fn apply_job_host_policy(
    root: &Path,
    job_id: JobId,
    url: &str,
    requested_connections: usize,
) -> usize {
    let Ok(store) = ProfileStore::load(root) else {
        return requested_connections;
    };
    if store.active_profile().is_none() {
        return requested_connections;
    }
    let eff = store.resolve_for_url(url, 3, 1, requested_connections);
    if let Some(speed) = eff.effective_speed_bps
        && eff.global_speed_bps.is_none_or(|g| speed < g)
    {
        let _ = throttle::set(root, Some(job_id), speed);
    }
    eff.effective_connections
}

fn read_diagnostics(root: &Path, filter_job: Option<u64>) -> Vec<DiagnosticEntry> {
    let Ok(text) = diagnostics::read_text(root, filter_job) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [job, attempt, time, state, category, detail, action] = fields.as_slice() else {
            continue;
        };
        let (Ok(job_id), Ok(attempt), Ok(timestamp_secs)) =
            (job.parse(), attempt.parse(), time.parse())
        else {
            continue;
        };
        out.push(DiagnosticEntry {
            job_id,
            attempt,
            timestamp_secs,
            state: (*state).to_owned(),
            category: (*category).to_owned(),
            detail: (*detail).to_owned(),
            action: (*action).to_owned(),
        });
    }
    out
}

fn read_extract_setting(root: &Path) -> bool {
    let path = root.join("desktop-settings.json");
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|v| v.get("extract").and_then(serde_json::Value::as_bool))
        .unwrap_or(false)
}

fn arg_val(args: &[String], idx: usize) -> Result<String, Error> {
    args.get(idx).cloned().ok_or(Error::Usage)
}

fn arg_u64(args: &[String], idx: usize) -> Result<u64, Error> {
    args.get(idx)
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or(Error::Usage)
}

fn arg_usize(args: &[String], idx: usize) -> Result<usize, Error> {
    args.get(idx)
        .and_then(|s| s.parse::<usize>().ok())
        .ok_or(Error::Usage)
}
