use crate::{Error, commands, schedule_watch};
use chrono::{DateTime, Utc};
use jd_download::{
    folderwatch::{
        DEFAULT_MAX_ENTRIES, DEFAULT_MAX_FILE_BYTES, DEFAULT_STABILITY_SECS, ImportMode,
        WatchRootSpec, WatchStore,
    },
    schedule::{
        ActiveWindow, Clock, DstAmbiguousPolicy, DstGapPolicy, DstPolicy, ManualClock,
        MissedRunPolicy, ScheduleAction, ScheduleEntry, ScheduleSpec, ScheduleStore, SystemClock,
        Trigger, Weekday, next_run_at,
    },
    throttle,
};
use serde::Serialize;
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

#[derive(Serialize)]
struct ScheduleListItem {
    #[serde(flatten)]
    entry: ScheduleEntry,
    next_run_at: Option<DateTime<Utc>>,
}

#[derive(Serialize)]
struct ScanSummary {
    imported: usize,
    rejected: usize,
    deduplicated: usize,
    pending_stability: usize,
}

pub async fn run_schedule(root: &Path, args: &[OsString]) -> Result<(), Error> {
    let mut iter = args.iter();
    let sub = iter
        .next()
        .and_then(|s| s.to_str())
        .ok_or(commands::Error::Usage)?;
    let store = ScheduleStore::open(&root.join("schedules.db")).await?;
    match sub {
        "add" => {
            let spec = parse_schedule_add(iter)?;
            let entry = store.add(spec, Utc::now()).await?;
            println!("added schedule #{} ({})", entry.id, entry.name);
        }
        "list" => run_schedule_list(&store, iter).await?,
        "enable" => {
            let id = parse_id(iter.next())?;
            store.set_enabled(id, true).await?;
            println!("enabled schedule #{id}");
        }
        "disable" => {
            let id = parse_id(iter.next())?;
            store.set_enabled(id, false).await?;
            println!("disabled schedule #{id}");
        }
        "remove" => {
            let id = parse_id(iter.next())?;
            store.remove(id).await?;
            println!("removed schedule #{id}");
        }
        "runs" => run_schedule_runs(&store, iter).await?,
        "notifications" => run_schedule_notifications(&store, iter).await?,
        "tick" => {
            let (now, boot_id) = parse_tick_args(iter)?;
            let mut dispatcher =
                schedule_watch::QueueDispatcher::new(root.to_path_buf(), store.clone());
            let runs = if let Some(ts) = now {
                let clock = ManualClock::new(ts);
                store.tick(&clock, &boot_id, &mut dispatcher).await?
            } else {
                store.tick(&SystemClock, &boot_id, &mut dispatcher).await?
            };
            println!("dispatched {} schedule run(s)", runs.len());
            for run in runs {
                println!(
                    "schedule={} slot={} status={:?} detail={}",
                    run.schedule_id, run.slot_key, run.status, run.detail
                );
            }
        }
        _ => return Err(commands::Error::Usage.into()),
    }
    Ok(())
}

async fn run_schedule_list(
    store: &ScheduleStore,
    iter: std::slice::Iter<'_, OsString>,
) -> Result<(), Error> {
    let json = parse_json_only(iter)?;
    let now = Utc::now();
    let entries = store.list().await?;
    if json {
        let items: Vec<ScheduleListItem> = entries
            .into_iter()
            .map(|entry| {
                let next = next_run_at(&entry, now);
                ScheduleListItem {
                    entry,
                    next_run_at: next,
                }
            })
            .collect();
        print_json(&items)?;
        return Ok(());
    }
    for entry in entries {
        println!(
            "#{}\t{}\tenabled={}\ttz={}\tlast_slot={}",
            entry.id,
            entry.name,
            entry.enabled,
            entry.timezone,
            entry.last_slot_key.as_deref().unwrap_or("-")
        );
    }
    Ok(())
}

async fn run_schedule_runs(
    store: &ScheduleStore,
    iter: std::slice::Iter<'_, OsString>,
) -> Result<(), Error> {
    let (filter, json) = parse_optional_id_and_json(iter)?;
    let runs = store.runs(filter).await?;
    if json {
        print_json(&runs)?;
        return Ok(());
    }
    for run in runs {
        println!(
            "#{}\tschedule={}\tslot={}\tstatus={:?}\tdetail={}",
            run.id, run.schedule_id, run.slot_key, run.status, run.detail
        );
    }
    Ok(())
}

async fn run_schedule_notifications(
    store: &ScheduleStore,
    iter: std::slice::Iter<'_, OsString>,
) -> Result<(), Error> {
    let json = parse_json_only(iter)?;
    let notes = store.notifications().await?;
    if json {
        print_json(&notes)?;
        return Ok(());
    }
    for note in notes {
        println!(
            "#{}\tschedule={}\tat={}\ttitle={}\tmessage={}",
            note.id,
            note.schedule_id,
            note.created_at.to_rfc3339(),
            note.title,
            note.message
        );
    }
    Ok(())
}

pub async fn run_watch(root: &Path, args: &[OsString]) -> Result<(), Error> {
    let mut iter = args.iter();
    let sub = iter
        .next()
        .and_then(|s| s.to_str())
        .ok_or(commands::Error::Usage)?;
    let store = WatchStore::open(&root.join("folderwatch.db")).await?;
    match sub {
        "add" => {
            let spec = parse_watch_add(iter)?;
            let entry = store.add_root(spec, Utc::now()).await?;
            println!("added watch root #{} ({})", entry.id, entry.path.display());
        }
        "list" => run_watch_list(&store, iter).await?,
        "enable" => {
            let id = parse_id(iter.next())?;
            store.set_enabled(id, true).await?;
            println!("enabled watch root #{id}");
        }
        "disable" => {
            let id = parse_id(iter.next())?;
            store.set_enabled(id, false).await?;
            println!("disabled watch root #{id}");
        }
        "set-mode" => {
            let id = parse_id(iter.next())?;
            let mode =
                ImportMode::parse_name(next_str(&mut iter)?).ok_or(commands::Error::Usage)?;
            store.set_import_mode(id, mode).await?;
            println!("set watch root #{id} mode={}", mode.as_str());
        }
        "set-destination" => {
            let id = parse_id(iter.next())?;
            let raw = iter.next().ok_or(commands::Error::Usage)?;
            if raw.to_str() == Some("--clear") {
                store.set_destination(id, None).await?;
                println!("cleared watch root #{id} destination");
            } else {
                let dest = PathBuf::from(raw);
                store.set_destination(id, Some(&dest)).await?;
                println!("set watch root #{id} destination={}", dest.display());
            }
        }
        "remove" => {
            let id = parse_id(iter.next())?;
            store.remove_root(id).await?;
            println!("removed watch root #{id}");
        }
        "scan" => run_watch_scan(root, &store, iter).await?,
        "status" => run_watch_status(&store, iter).await?,
        _ => return Err(commands::Error::Usage.into()),
    }
    Ok(())
}

async fn run_watch_list(
    store: &WatchStore,
    iter: std::slice::Iter<'_, OsString>,
) -> Result<(), Error> {
    let json = parse_json_only(iter)?;
    let roots = store.list_roots().await?;
    if json {
        print_json(&roots)?;
        return Ok(());
    }
    for entry in roots {
        println!(
            "#{}\t{}\tenabled={}\tmode={}\tdest={}\tstability={}s\tprocessed={}",
            entry.id,
            entry.path.display(),
            entry.enabled,
            entry.import_mode.as_str(),
            entry
                .destination_dir
                .as_ref()
                .map_or_else(|| "-".to_owned(), |p| p.display().to_string()),
            entry.stability_secs,
            entry
                .processed_dir
                .as_ref()
                .map_or_else(|| "-".to_owned(), |p| p.display().to_string())
        );
    }
    Ok(())
}

async fn run_watch_scan(
    root: &Path,
    store: &WatchStore,
    iter: std::slice::Iter<'_, OsString>,
) -> Result<(), Error> {
    let opts = parse_scan_args(iter)?;
    let mut importer = schedule_watch::CatalogImporter::new(root.to_path_buf());
    let report = match (opts.now, opts.root_id) {
        (Some(ts), Some(id)) => {
            let clock = ManualClock::new(ts);
            store.scan_root_by_id(id, &clock, &mut importer).await?
        }
        (None, Some(id)) => {
            store
                .scan_root_by_id(id, &SystemClock, &mut importer)
                .await?
        }
        (Some(ts), None) => {
            let clock = ManualClock::new(ts);
            store.scan(&clock, &mut importer).await?
        }
        (None, None) => store.scan(&SystemClock, &mut importer).await?,
    };
    if opts.json {
        print_json(&ScanSummary {
            imported: report.imported.len(),
            rejected: report.rejected.len(),
            deduplicated: report.deduplicated,
            pending_stability: report.pending_stability,
        })?;
        return Ok(());
    }
    println!(
        "imported={} rejected={} deduplicated={} pending={}",
        report.imported.len(),
        report.rejected.len(),
        report.deduplicated,
        report.pending_stability
    );
    Ok(())
}

async fn run_watch_status(
    store: &WatchStore,
    iter: std::slice::Iter<'_, OsString>,
) -> Result<(), Error> {
    let (filter, json) = parse_optional_id_and_json(iter)?;
    let records = store.imports(filter).await?;
    if json {
        print_json(&records)?;
        return Ok(());
    }
    for rec in records {
        println!(
            "#{}\troot={}\tstatus={:?}\timported={}\tdups={}\tunsupported={}\tpath={}\tdiag={}",
            rec.id,
            rec.root_id,
            rec.status,
            rec.imported_count,
            rec.skipped_duplicates,
            rec.unsupported.len(),
            rec.source_path.display(),
            rec.diagnostics
        );
    }
    Ok(())
}

fn print_json<T: Serialize>(value: &T) -> Result<(), Error> {
    let out = serde_json::to_string_pretty(value)
        .map_err(|err| Error::from(std::io::Error::other(err.to_string())))?;
    println!("{out}");
    Ok(())
}

fn parse_json_only(mut iter: std::slice::Iter<'_, OsString>) -> Result<bool, commands::Error> {
    match iter.next() {
        None => Ok(false),
        Some(flag) if flag.to_str() == Some("--json") && iter.next().is_none() => Ok(true),
        _ => Err(commands::Error::Usage),
    }
}

fn parse_optional_id_and_json(
    iter: std::slice::Iter<'_, OsString>,
) -> Result<(Option<u64>, bool), commands::Error> {
    let mut filter = None;
    let mut json = false;
    for arg in iter {
        if arg.to_str() == Some("--json") {
            json = true;
        } else if filter.is_none() {
            filter = Some(parse_id(Some(arg))?);
        } else {
            return Err(commands::Error::Usage);
        }
    }
    Ok((filter, json))
}

fn parse_id(raw: Option<&OsString>) -> Result<u64, commands::Error> {
    let text = raw.and_then(|s| s.to_str()).ok_or(commands::Error::Usage)?;
    text.parse::<u64>().map_err(|_| commands::Error::Id)
}

fn next_str<'a>(iter: &mut std::slice::Iter<'a, OsString>) -> Result<&'a str, commands::Error> {
    iter.next()
        .and_then(|s| s.to_str())
        .ok_or(commands::Error::Usage)
}

fn parse_hhmm(raw: &str) -> Result<(u8, u8), commands::Error> {
    let (h, m) = raw.split_once(':').ok_or(commands::Error::Usage)?;
    let hour = h.parse::<u8>().map_err(|_| commands::Error::Usage)?;
    let minute = m.parse::<u8>().map_err(|_| commands::Error::Usage)?;
    Ok((hour, minute))
}

fn parse_days(raw: &str) -> Result<Vec<Weekday>, commands::Error> {
    let mut days = Vec::new();
    for part in raw.split(',') {
        let day = Weekday::parse_name(part).ok_or(commands::Error::Usage)?;
        if !days.contains(&day) {
            days.push(day);
        }
    }
    if days.is_empty() {
        return Err(commands::Error::Usage);
    }
    Ok(days)
}

fn parse_rfc3339(raw: &str) -> Result<DateTime<Utc>, commands::Error> {
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|_| commands::Error::Usage)
}

#[derive(Default)]
struct ScheduleFlags {
    name: Option<String>,
    enabled: bool,
    trigger_kind: Option<String>,
    at: Option<DateTime<Utc>>,
    time: Option<(u8, u8)>,
    days: Option<Vec<Weekday>>,
    every_secs: Option<u64>,
    start: Option<DateTime<Utc>>,
    timezone: String,
    dst: DstPolicy,
    window_range: Option<((u8, u8), (u8, u8))>,
    window_days: Option<Vec<Weekday>>,
    missed_kind: Option<String>,
    max_delay: Option<u64>,
    action_kind: Option<String>,
    package: Option<String>,
    rate: Option<u64>,
    job_id: Option<u64>,
    jobs: Option<u16>,
    per_host: Option<u16>,
    connections: Option<u16>,
    title: Option<String>,
    message: Option<String>,
    profile: Option<String>,
}

fn parse_schedule_add(
    mut iter: std::slice::Iter<'_, OsString>,
) -> Result<ScheduleSpec, commands::Error> {
    let mut f = ScheduleFlags {
        enabled: true,
        timezone: "UTC".to_owned(),
        ..ScheduleFlags::default()
    };
    while let Some(flag) = iter.next() {
        match flag.to_str() {
            Some("--name") => f.name = Some(next_str(&mut iter)?.to_owned()),
            Some("--disabled") => f.enabled = false,
            Some("--trigger") => f.trigger_kind = Some(next_str(&mut iter)?.to_owned()),
            Some("--at") => f.at = Some(parse_rfc3339(next_str(&mut iter)?)?),
            Some("--time") => f.time = Some(parse_hhmm(next_str(&mut iter)?)?),
            Some("--days") => f.days = Some(parse_days(next_str(&mut iter)?)?),
            Some("--every-secs") => {
                f.every_secs = Some(
                    next_str(&mut iter)?
                        .parse()
                        .map_err(|_| commands::Error::Usage)?,
                );
            }
            Some("--start") => f.start = Some(parse_rfc3339(next_str(&mut iter)?)?),
            Some("--tz") => next_str(&mut iter)?.clone_into(&mut f.timezone),
            Some("--dst-gap") => {
                f.dst.gap = match next_str(&mut iter)? {
                    "next-valid" => DstGapPolicy::NextValid,
                    "skip" => DstGapPolicy::Skip,
                    _ => return Err(commands::Error::Usage),
                };
            }
            Some("--dst-ambiguous") => {
                f.dst.ambiguous = match next_str(&mut iter)? {
                    "earliest" => DstAmbiguousPolicy::Earliest,
                    "latest" => DstAmbiguousPolicy::Latest,
                    _ => return Err(commands::Error::Usage),
                };
            }
            Some("--window") => {
                let raw = next_str(&mut iter)?;
                let (s, e) = raw.split_once('-').ok_or(commands::Error::Usage)?;
                f.window_range = Some((parse_hhmm(s)?, parse_hhmm(e)?));
            }
            Some("--window-days") => f.window_days = Some(parse_days(next_str(&mut iter)?)?),
            Some("--missed") => f.missed_kind = Some(next_str(&mut iter)?.to_owned()),
            Some("--max-delay") => {
                f.max_delay = Some(
                    next_str(&mut iter)?
                        .parse()
                        .map_err(|_| commands::Error::Usage)?,
                );
            }
            Some("--action") => f.action_kind = Some(next_str(&mut iter)?.to_owned()),
            Some("--package") => f.package = Some(next_str(&mut iter)?.to_owned()),
            Some("--rate") => f.rate = Some(throttle::parse(next_str(&mut iter)?)?),
            Some("--job") => {
                f.job_id = Some(
                    next_str(&mut iter)?
                        .parse()
                        .map_err(|_| commands::Error::Id)?,
                );
            }
            Some("--jobs") => {
                f.jobs = Some(
                    next_str(&mut iter)?
                        .parse()
                        .map_err(|_| commands::Error::Usage)?,
                );
            }
            Some("--per-host") => {
                f.per_host = Some(
                    next_str(&mut iter)?
                        .parse()
                        .map_err(|_| commands::Error::Usage)?,
                );
            }
            Some("--connections") => {
                f.connections = Some(
                    next_str(&mut iter)?
                        .parse()
                        .map_err(|_| commands::Error::Usage)?,
                );
            }
            Some("--title") => f.title = Some(next_str(&mut iter)?.to_owned()),
            Some("--message") => f.message = Some(next_str(&mut iter)?.to_owned()),
            Some("--profile") => f.profile = Some(next_str(&mut iter)?.to_owned()),
            _ => return Err(commands::Error::Usage),
        }
    }
    build_schedule_spec(f)
}

fn build_schedule_spec(f: ScheduleFlags) -> Result<ScheduleSpec, commands::Error> {
    let name = f.name.ok_or(commands::Error::Usage)?;
    let trigger = match f.trigger_kind.as_deref() {
        Some("once") => Trigger::Once {
            at_utc: f.at.ok_or(commands::Error::Usage)?,
        },
        Some("daily") => {
            let (hour, minute) = f.time.ok_or(commands::Error::Usage)?;
            Trigger::Daily { hour, minute }
        }
        Some("weekly") => {
            let (hour, minute) = f.time.ok_or(commands::Error::Usage)?;
            let days = f.days.ok_or(commands::Error::Usage)?;
            Trigger::Weekly { days, hour, minute }
        }
        Some("interval") => Trigger::Interval {
            start_utc: f.start.unwrap_or_else(|| SystemClock.now()),
            every_secs: f.every_secs.ok_or(commands::Error::Usage)?,
        },
        Some("startup") => Trigger::Startup,
        _ => return Err(commands::Error::Usage),
    };
    let action = match f.action_kind.as_deref() {
        Some("start") => ScheduleAction::StartQueue,
        Some("pause") => ScheduleAction::PauseQueue,
        Some("resume") => ScheduleAction::ResumeQueue,
        Some("stop") => ScheduleAction::StopQueue,
        Some("package-enable") => ScheduleAction::SetPackageState {
            package: f.package.ok_or(commands::Error::Usage)?,
            enabled: true,
        },
        Some("package-disable") => ScheduleAction::SetPackageState {
            package: f.package.ok_or(commands::Error::Usage)?,
            enabled: false,
        },
        Some("limit") => ScheduleAction::SetSpeedLimit {
            bytes_per_second: f.rate.ok_or(commands::Error::Usage)?,
            job_id: f.job_id,
        },
        Some("concurrency") => ScheduleAction::SetConcurrency {
            jobs: f.jobs,
            per_host: f.per_host,
            connections: f.connections,
        },
        Some("notify") => ScheduleAction::Notify {
            title: f.title.ok_or(commands::Error::Usage)?,
            message: f.message.unwrap_or_default(),
        },
        Some("profile") => ScheduleAction::ApplySpeedProfile {
            profile_name: f.profile.ok_or(commands::Error::Usage)?,
        },
        _ => return Err(commands::Error::Usage),
    };
    let window = f.window_range.map(|((sh, sm), (eh, em))| ActiveWindow {
        start_hour: sh,
        start_minute: sm,
        end_hour: eh,
        end_minute: em,
        days: f.window_days,
    });
    let missed = match f.missed_kind.as_deref() {
        None | Some("skip") => MissedRunPolicy::Skip,
        Some("run-once") => MissedRunPolicy::RunOnceIfMissed {
            max_delay_secs: f.max_delay,
        },
        _ => return Err(commands::Error::Usage),
    };
    Ok(ScheduleSpec {
        name,
        enabled: f.enabled,
        trigger,
        timezone: f.timezone,
        dst: f.dst,
        window,
        missed,
        action,
    })
}

fn parse_tick_args(
    mut iter: std::slice::Iter<'_, OsString>,
) -> Result<(Option<DateTime<Utc>>, String), commands::Error> {
    let mut now = None;
    let mut boot_id = "manual-cli".to_owned();
    while let Some(flag) = iter.next() {
        match flag.to_str() {
            Some("--now") => now = Some(parse_rfc3339(next_str(&mut iter)?)?),
            Some("--boot-id") => next_str(&mut iter)?.clone_into(&mut boot_id),
            _ => return Err(commands::Error::Usage),
        }
    }
    Ok((now, boot_id))
}

struct ScanArgs {
    now: Option<DateTime<Utc>>,
    root_id: Option<u64>,
    json: bool,
}

fn parse_scan_args(mut iter: std::slice::Iter<'_, OsString>) -> Result<ScanArgs, commands::Error> {
    let mut args = ScanArgs {
        now: None,
        root_id: None,
        json: false,
    };
    while let Some(flag) = iter.next() {
        match flag.to_str() {
            Some("--now") => args.now = Some(parse_rfc3339(next_str(&mut iter)?)?),
            Some("--root") => args.root_id = Some(parse_id(iter.next())?),
            Some("--json") => args.json = true,
            _ => return Err(commands::Error::Usage),
        }
    }
    Ok(args)
}

fn parse_watch_add(
    mut iter: std::slice::Iter<'_, OsString>,
) -> Result<WatchRootSpec, commands::Error> {
    let dir = PathBuf::from(iter.next().ok_or(commands::Error::Usage)?);
    let mut spec = WatchRootSpec {
        path: dir,
        enabled: true,
        processed_dir: None,
        destination_dir: None,
        import_mode: ImportMode::LinkGrabber,
        stability_secs: DEFAULT_STABILITY_SECS,
        max_file_bytes: DEFAULT_MAX_FILE_BYTES,
        max_entries: DEFAULT_MAX_ENTRIES,
    };
    while let Some(flag) = iter.next() {
        match flag.to_str() {
            Some("--processed") => {
                spec.processed_dir =
                    Some(PathBuf::from(iter.next().ok_or(commands::Error::Usage)?));
            }
            Some("--destination") => {
                spec.destination_dir =
                    Some(PathBuf::from(iter.next().ok_or(commands::Error::Usage)?));
            }
            Some("--mode") => {
                spec.import_mode =
                    ImportMode::parse_name(next_str(&mut iter)?).ok_or(commands::Error::Usage)?;
            }
            Some("--stability") => {
                spec.stability_secs = next_str(&mut iter)?
                    .parse()
                    .map_err(|_| commands::Error::Usage)?;
            }
            Some("--max-bytes") => {
                spec.max_file_bytes = next_str(&mut iter)?
                    .parse()
                    .map_err(|_| commands::Error::Usage)?;
            }
            Some("--max-entries") => {
                spec.max_entries = next_str(&mut iter)?
                    .parse()
                    .map_err(|_| commands::Error::Usage)?;
            }
            Some("--disabled") => spec.enabled = false,
            _ => return Err(commands::Error::Usage),
        }
    }
    Ok(spec)
}
