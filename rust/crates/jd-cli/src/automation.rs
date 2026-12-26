use crate::Error;
use jd_download::automation::{
    ActionSpec, AdapterBundle, ApprovedDestinationMover, ApprovedRoot, ArchiveExisting,
    AutomationEngine, AutomationError, AutomationEvent, AutomationStore, ConditionSet,
    FakeQueueController, InertMediaConverter, InertPowerExecutor, LocalArchiveExtractor,
    MediaPreset, NotificationUrgency, PowerMode, QueueAutomationTracker, RecordingNotifier, Rule,
    SizeBound, TextOp, TextPredicate, TriggerKind, work_state_from_catalog,
};
use jd_download::catalog::{Catalog, Job, State};
use jd_download::checkpoint::JobId;
use jd_download::packages::Package;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const RULES_USAGE: &str = "Usage: jd-cli [--state DIR] rules list|add-root|create|edit|remove|enable|disable|test|dry-run|power-consent|history|recover ...";

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn next_str(args: &mut impl Iterator<Item = OsString>) -> Result<String, AutomationError> {
    args.next()
        .and_then(|s| s.into_string().ok())
        .ok_or_else(|| AutomationError::Validation(String::from(RULES_USAGE)))
}

fn parse_trigger(raw: &str) -> Result<TriggerKind, AutomationError> {
    match raw {
        "none" => Ok(TriggerKind::None),
        "file_completed" => Ok(TriggerKind::FileCompleted),
        "package_completed" => Ok(TriggerKind::PackageCompleted),
        "transfer_failed" => Ok(TriggerKind::TransferFailed),
        "low_disk_space" => Ok(TriggerKind::LowDiskSpace),
        "all_work_done" => Ok(TriggerKind::AllWorkDone),
        "media_ready" => Ok(TriggerKind::MediaReady),
        other => Err(AutomationError::Validation(format!(
            "unknown trigger '{other}'"
        ))),
    }
}

fn parse_power_mode(raw: &str) -> Result<PowerMode, AutomationError> {
    match raw {
        "shutdown" => Ok(PowerMode::Shutdown),
        "logoff" => Ok(PowerMode::Logoff),
        "standby" => Ok(PowerMode::Standby),
        "hibernate" => Ok(PowerMode::Hibernate),
        "close" | "close_app" => Ok(PowerMode::CloseApp),
        other => Err(AutomationError::Validation(format!(
            "unknown power mode '{other}'"
        ))),
    }
}

fn parse_action(raw: &str) -> Result<ActionSpec, AutomationError> {
    let mut parts = raw.splitn(3, ':');
    let kind = parts.next().unwrap_or_default();
    match kind {
        "notify" => {
            let title = parts
                .next()
                .ok_or_else(|| AutomationError::Validation(String::from("notify:TITLE:BODY")))?;
            let body = parts
                .next()
                .ok_or_else(|| AutomationError::Validation(String::from("notify:TITLE:BODY")))?;
            Ok(ActionSpec::Notify {
                title: title.to_owned(),
                body: body.to_owned(),
                urgency: NotificationUrgency::Normal,
            })
        }
        "move" => {
            let root_alias = parts
                .next()
                .ok_or_else(|| AutomationError::Validation(String::from("move:ALIAS[:SUBPATH]")))?;
            let subpath = parts.next().filter(|s| !s.is_empty()).map(str::to_owned);
            Ok(ActionSpec::MoveToApprovedDestination {
                root_alias: root_alias.to_owned(),
                subpath,
            })
        }
        "pause" => {
            let reason = raw
                .strip_prefix("pause:")
                .ok_or_else(|| AutomationError::Validation(String::from("pause:REASON")))?;
            Ok(ActionSpec::PauseQueue {
                reason: reason.to_owned(),
            })
        }
        "extract" => {
            let existing = match parts.next() {
                None | Some("" | "fail") => ArchiveExisting::Fail,
                Some("skip") => ArchiveExisting::Skip,
                Some("rename") => ArchiveExisting::Rename,
                Some(other) => {
                    return Err(AutomationError::Validation(format!(
                        "unknown extract policy '{other}'"
                    )));
                }
            };
            let delete_archive = parts.next() == Some("delete");
            Ok(ActionSpec::ExtractArchive {
                existing,
                delete_archive,
            })
        }
        "convert" => {
            let preset = match parts.next() {
                Some("mp3") => MediaPreset::AudioExtractMp3,
                Some("opus") => MediaPreset::AudioExtractOpus,
                Some("mp4") => MediaPreset::RemuxMp4,
                Some("mkv") => MediaPreset::RemuxMkv,
                Some("aac") => MediaPreset::NormalizeAac,
                _ => {
                    return Err(AutomationError::Validation(String::from(
                        "convert:mp3|opus|mp4|mkv|aac",
                    )));
                }
            };
            Ok(ActionSpec::ConvertMediaPreset { preset })
        }
        "power" => {
            let mode = parse_power_mode(parts.next().unwrap_or_default())?;
            let countdown_secs = match parts.next() {
                None | Some("") => 60,
                Some(secs) => secs.parse::<u16>().map_err(|_| {
                    AutomationError::Validation(String::from("invalid power countdown seconds"))
                })?,
            };
            Ok(ActionSpec::PowerAction {
                mode,
                countdown_secs,
            })
        }
        other => Err(AutomationError::Validation(format!(
            "unsupported action '{other}'; arbitrary scripts or commands are forbidden"
        ))),
    }
}

pub fn run(root: &Path, raw_args: &[OsString]) -> Result<(), Error> {
    let store = AutomationStore::open(root)?;
    let mut args = raw_args.iter().cloned();
    let sub = next_str(&mut args)?;
    match sub.as_str() {
        "list" => cmd_list(&store, &mut args)?,
        "add-root" => cmd_add_root(&store, &mut args)?,
        "create" => cmd_create(&store, &mut args)?,
        "edit" => cmd_edit(&store, &mut args)?,
        "remove" => {
            let id = next_str(&mut args)?;
            store.remove_rule(&id)?;
            println!("Removed rule {id}");
        }
        "enable" => {
            let id = next_str(&mut args)?;
            store.set_rule_enabled(&id, true)?;
            println!("Enabled rule {id}");
        }
        "disable" => {
            let id = next_str(&mut args)?;
            store.set_rule_enabled(&id, false)?;
            println!("Disabled rule {id}");
        }
        "test" => cmd_test(&store, &mut args, true)?,
        "dry-run" => cmd_test(&store, &mut args, false)?,
        "power-consent" => cmd_power_consent(&store, &mut args)?,
        "history" => cmd_history(&store, &mut args)?,
        "recover" => {
            let report = store.recover_on_restart(now_unix_secs())?;
            println!(
                "recovered_in_flight={} aborted_pending_power={}",
                report.recovered_in_flight, report.aborted_pending_power
            );
        }
        _ => return Err(AutomationError::Validation(String::from(RULES_USAGE)).into()),
    }
    Ok(())
}

fn parse_json_opt(args: &mut impl Iterator<Item = OsString>) -> Result<bool, AutomationError> {
    match args.next() {
        None => Ok(false),
        Some(flag) if flag.to_str() == Some("--json") && args.next().is_none() => Ok(true),
        _ => Err(AutomationError::Validation(String::from(RULES_USAGE))),
    }
}

fn cmd_list(
    store: &AutomationStore,
    args: &mut impl Iterator<Item = OsString>,
) -> Result<(), AutomationError> {
    let json = parse_json_opt(args)?;
    let ruleset = store.load_rules()?;
    if json {
        let out = serde_json::to_string_pretty(&ruleset)
            .map_err(|err| AutomationError::Validation(err.to_string()))?;
        println!("{out}");
        return Ok(());
    }
    for root in &ruleset.approved_roots {
        println!("root {} {}", root.alias, root.path.display());
    }
    for rule in &ruleset.rules {
        let state = if rule.enabled { "enabled" } else { "disabled" };
        println!(
            "rule {} {} {:?} actions={} name={}",
            rule.id,
            state,
            rule.trigger,
            rule.actions.len(),
            rule.name
        );
    }
    Ok(())
}

fn cmd_add_root(
    store: &AutomationStore,
    args: &mut impl Iterator<Item = OsString>,
) -> Result<(), AutomationError> {
    let alias = next_str(args)?;
    let path = PathBuf::from(next_str(args)?);
    let mut ruleset = store.load_rules()?;
    ruleset.approved_roots.retain(|r| r.alias != alias);
    ruleset.approved_roots.push(ApprovedRoot {
        alias: alias.clone(),
        path,
    });
    store.save_rules(&ruleset)?;
    println!("Added approved root {alias}");
    Ok(())
}

fn cmd_create(
    store: &AutomationStore,
    args: &mut impl Iterator<Item = OsString>,
) -> Result<(), AutomationError> {
    let mut rule = Rule::default();
    let mut conditions = ConditionSet::default();
    while let Some(flag) = args.next() {
        let flag = flag
            .into_string()
            .map_err(|_| AutomationError::Validation(String::from(RULES_USAGE)))?;
        match flag.as_str() {
            "--id" => rule.id = next_str(args)?,
            "--name" => rule.name = next_str(args)?,
            "--trigger" => rule.trigger = parse_trigger(&next_str(args)?)?,
            "--action" => rule.actions.push(parse_action(&next_str(args)?)?),
            "--filename" => {
                conditions.filename = Some(TextPredicate::new(TextOp::Wildcard, next_str(args)?));
            }
            "--package" => {
                conditions.package_name = Some(TextPredicate::new(TextOp::Exact, next_str(args)?));
            }
            "--ext" => conditions.extensions.push(next_str(args)?),
            "--min-bytes" => {
                let min = next_str(args)?.parse::<u64>().map_err(|_| {
                    AutomationError::Validation(String::from("invalid --min-bytes"))
                })?;
                let bound = conditions.size_bytes.get_or_insert_with(SizeBound::default);
                bound.min_bytes = Some(min);
            }
            "--free-below" => {
                conditions.free_bytes_below =
                    Some(next_str(args)?.parse::<u64>().map_err(|_| {
                        AutomationError::Validation(String::from("invalid --free-below"))
                    })?);
            }
            "--enabled" => rule.enabled = true,
            _ => {
                return Err(AutomationError::Validation(format!(
                    "unknown flag '{flag}'"
                )));
            }
        }
    }
    rule.conditions = conditions;
    let id = rule.id.clone();
    store.upsert_rule(rule)?;
    println!("Created rule {id}");
    Ok(())
}

fn cmd_edit(
    store: &AutomationStore,
    args: &mut impl Iterator<Item = OsString>,
) -> Result<(), AutomationError> {
    let id = next_str(args)?;
    let ruleset = store.load_rules()?;
    let mut rule = ruleset
        .rules
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(|| AutomationError::RuleNotFound(id.clone()))?;
    while let Some(flag) = args.next() {
        let flag = flag
            .into_string()
            .map_err(|_| AutomationError::Validation(String::from(RULES_USAGE)))?;
        match flag.as_str() {
            "--name" => rule.name = next_str(args)?,
            "--trigger" => rule.trigger = parse_trigger(&next_str(args)?)?,
            "--action" => rule.actions = vec![parse_action(&next_str(args)?)?],
            "--enable" => rule.enabled = true,
            "--disable" => rule.enabled = false,
            _ => {
                return Err(AutomationError::Validation(format!(
                    "unknown flag '{flag}'"
                )));
            }
        }
    }
    store.upsert_rule(rule)?;
    println!("Updated rule {id}");
    Ok(())
}

fn cmd_test(
    store: &AutomationStore,
    args: &mut impl Iterator<Item = OsString>,
    single_rule: bool,
) -> Result<(), AutomationError> {
    let target_id = if single_rule {
        Some(next_str(args)?)
    } else {
        None
    };
    let flag = next_str(args)?;
    if flag != "--event-json" {
        return Err(AutomationError::Validation(String::from(
            "expected --event-json JSON",
        )));
    }
    let raw_json = next_str(args)?;
    let event: AutomationEvent = serde_json::from_str(&raw_json)?;
    let mut ruleset = store.load_rules()?;
    if let Some(id) = target_id {
        ruleset.rules.retain(|r| r.id == id);
        if ruleset.rules.is_empty() {
            return Err(AutomationError::RuleNotFound(id));
        }
    }
    let ledger = store.load_ledger()?;
    let report = AutomationEngine.dry_run(&ruleset, &ledger, &event, now_unix_secs());
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

fn cmd_power_consent(
    store: &AutomationStore,
    args: &mut impl Iterator<Item = OsString>,
) -> Result<(), AutomationError> {
    let action = next_str(args)?;
    let mut ruleset = store.load_rules()?;
    match action.as_str() {
        "status" => {
            println!("{}", serde_json::to_string_pretty(&ruleset.power_consent)?);
        }
        "revoke" => {
            ruleset.power_consent.revoke();
            store.save_rules(&ruleset)?;
            println!("Revoked power consent");
        }
        "grant" => {
            let mut modes = Vec::new();
            let mut countdown = 60u16;
            let mut note = String::from("explicit CLI consent");
            while let Some(flag) = args.next() {
                let flag = flag
                    .into_string()
                    .map_err(|_| AutomationError::Validation(String::from(RULES_USAGE)))?;
                match flag.as_str() {
                    "--mode" => modes.push(parse_power_mode(&next_str(args)?)?),
                    "--countdown" => {
                        countdown = next_str(args)?.parse::<u16>().map_err(|_| {
                            AutomationError::Validation(String::from("invalid --countdown"))
                        })?;
                    }
                    "--note" => note = next_str(args)?,
                    _ => {
                        return Err(AutomationError::Validation(format!(
                            "unknown flag '{flag}'"
                        )));
                    }
                }
            }
            ruleset
                .power_consent
                .grant(modes, countdown, note, now_unix_secs())?;
            store.save_rules(&ruleset)?;
            println!("Granted power consent");
        }
        _ => {
            return Err(AutomationError::Validation(String::from(
                "power-consent expects status|grant|revoke",
            )));
        }
    }
    Ok(())
}

fn cmd_history(
    store: &AutomationStore,
    args: &mut impl Iterator<Item = OsString>,
) -> Result<(), AutomationError> {
    let json = parse_json_opt(args)?;
    let ledger = store.load_ledger()?;
    if json {
        let out = serde_json::to_string_pretty(&ledger.audit_log)
            .map_err(|err| AutomationError::Validation(err.to_string()))?;
        println!("{out}");
        return Ok(());
    }
    for rec in &ledger.audit_log {
        println!(
            "{} {} {} {} {}",
            rec.timestamp_unix_secs, rec.rule_id, rec.dedup_key, rec.status, rec.detail
        );
    }
    Ok(())
}

pub async fn dispatch_queue_batch(
    root: &Path,
    catalog: &Catalog,
    jobs: &[Job],
    bindings: &HashMap<JobId, Package>,
    outcomes: &[(JobId, State)],
) -> Result<(), Error> {
    let store = AutomationStore::open(root)?;
    let ruleset = store.load_rules()?;
    if !ruleset.rules.iter().any(|r| r.enabled) {
        return Ok(());
    }
    let now = now_unix_secs();
    let _ = store.recover_on_restart(now)?;

    let mut tracker = QueueAutomationTracker::default();
    let mut job_map: HashMap<JobId, &Job> = HashMap::new();
    for job in jobs {
        let pkg = bindings.get(&job.id).map(|p| p.name.as_str());
        tracker.register_job(job.id, pkg);
        job_map.insert(job.id, job);
    }

    let mut events = Vec::new();
    for (id, state) in outcomes {
        if let Some(job) = job_map.get(id) {
            let pkg = bindings.get(id).map(|p| p.name.as_str());
            events.extend(tracker.record_outcome(job, pkg, *state, None, now));
        }
    }

    let all_jobs = catalog.list().await?;
    let work_state = work_state_from_catalog(
        &all_jobs,
        tracker.completed_in_run(),
        tracker.failed_in_run(),
        0,
        0,
    );
    if let Some(done_ev) = tracker.all_work_done_event(&format!("cli-{now}"), work_state, now) {
        events.push(done_ev);
    }

    let mut notifier = RecordingNotifier::default();
    let mut queue = FakeQueueController::with_state(work_state);
    let mut mover = ApprovedDestinationMover;
    let mut extractor = LocalArchiveExtractor;
    let mut converter = InertMediaConverter::default();
    let mut power = InertPowerExecutor::default();
    let mut bundle = AdapterBundle {
        notifier: &mut notifier,
        queue: &mut queue,
        mover: &mut mover,
        extractor: &mut extractor,
        converter: &mut converter,
        power: &mut power,
    };

    for event in &events {
        let _ = AutomationEngine.dispatch(&store, event, &mut bundle, now)?;
    }
    for note in &notifier.sent {
        println!("automation notify: {} - {}", note.title, note.body);
    }
    if !queue.paused_reasons.is_empty() {
        jd_download::live_queue::LiveQueueStore::submit(
            &root.join("live_queue.db"),
            &jd_download::live_queue::QueueCommand::GlobalPause,
        )
        .await
        .map_err(std::io::Error::other)?;
    }
    Ok(())
}
