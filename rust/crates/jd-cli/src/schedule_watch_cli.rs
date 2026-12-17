use crate::{Error, commands, schedule_watch};
use chrono::{DateTime, Utc};
use jd_download::{
    folderwatch::{
        DEFAULT_MAX_ENTRIES, DEFAULT_MAX_FILE_BYTES, DEFAULT_STABILITY_SECS, WatchRootSpec,
        WatchStore,
    },
    schedule::{
        ActiveWindow, Clock, DstAmbiguousPolicy, DstGapPolicy, DstPolicy, ManualClock,
        MissedRunPolicy, ScheduleAction, ScheduleSpec, ScheduleStore, SystemClock, Trigger,
        Weekday,
    },
    throttle,
};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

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
        "list" => {
            for entry in store.list().await? {
                println!(
                    "#{}\t{}\tenabled={}\ttz={}\tlast_slot={}",
                    entry.id,
                    entry.name,
                    entry.enabled,
                    entry.timezone,
                    entry.last_slot_key.as_deref().unwrap_or("-")
                );
            }
        }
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
        "runs" => {
            let filter = iter.next().map(|s| parse_id(Some(s))).transpose()?;
            for run in store.runs(filter).await? {
                println!(
                    "#{}\tschedule={}\tslot={}\tstatus={:?}\tdetail={}",
                    run.id, run.schedule_id, run.slot_key, run.status, run.detail
                );
            }
        }
        "notifications" => {
            for note in store.notifications().await? {
                println!(
                    "#{}\tschedule={}\tat={}\ttitle={}\tmessage={}",
                    note.id,
                    note.schedule_id,
                    note.created_at.to_rfc3339(),
                    note.title,
                    note.message
                );
            }
        }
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
        "list" => {
            for entry in store.list_roots().await? {
                println!(
                    "#{}\t{}\tenabled={}\tstability={}s\tprocessed={}",
                    entry.id,
                    entry.path.display(),
                    entry.enabled,
                    entry.stability_secs,
                    entry
                        .processed_dir
                        .as_ref()
                        .map_or_else(|| "-".to_owned(), |p| p.display().to_string())
                );
            }
        }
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
        "remove" => {
            let id = parse_id(iter.next())?;
            store.remove_root(id).await?;
            println!("removed watch root #{id}");
        }
        "scan" => {
            let now = parse_optional_now(iter)?;
            let mut importer = schedule_watch::CatalogImporter::new(root.to_path_buf());
            let report = if let Some(ts) = now {
                let clock = ManualClock::new(ts);
                store.scan(&clock, &mut importer).await?
            } else {
                store.scan(&SystemClock, &mut importer).await?
            };
            println!(
                "imported={} rejected={} deduplicated={} pending={}",
                report.imported.len(),
                report.rejected.len(),
                report.deduplicated,
                report.pending_stability
            );
        }
        "status" => {
            let filter = iter.next().map(|s| parse_id(Some(s))).transpose()?;
            for rec in store.imports(filter).await? {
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
        }
        _ => return Err(commands::Error::Usage.into()),
    }
    Ok(())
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

fn parse_optional_now(
    mut iter: std::slice::Iter<'_, OsString>,
) -> Result<Option<DateTime<Utc>>, commands::Error> {
    let mut now = None;
    while let Some(flag) = iter.next() {
        match flag.to_str() {
            Some("--now") => now = Some(parse_rfc3339(next_str(&mut iter)?)?),
            _ => return Err(commands::Error::Usage),
        }
    }
    Ok(now)
}

fn parse_watch_add(
    mut iter: std::slice::Iter<'_, OsString>,
) -> Result<WatchRootSpec, commands::Error> {
    let dir = PathBuf::from(iter.next().ok_or(commands::Error::Usage)?);
    let mut spec = WatchRootSpec {
        path: dir,
        enabled: true,
        processed_dir: None,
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
