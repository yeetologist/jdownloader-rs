use jd_download::automation::{
    ActionSpec, ActionStatus, AdapterBundle, ApprovedDestinationMover, ApprovedRoot,
    ArchiveExisting, AutomationEngine, AutomationError, AutomationEvent, AutomationStore,
    ConditionSet, CountdownStatus, EventPayload, ExecutionLimits, FakeQueueController,
    InertMediaConverter, InertPowerExecutor, LocalArchiveExtractor, MediaKind, MediaPreset,
    NotificationUrgency, PersistedPowerState, PowerBlockReason, PowerMode, QueueAutomationTracker,
    RecordingNotifier, Rule, RuleSet, SCHEMA_VERSION, ScheduledActionOutcome,
    ScheduledActionRequest, SizeBound, SkipReason, TextOp, TextPredicate, TriggerKind, WorkState,
    event_from_bus_event, low_disk_event, run_scheduled_action, work_state_from_catalog,
};
use jd_download::catalog::{Catalog, State};
use jd_download::checkpoint::JobId;
use jd_download::events::{Cursor, EventBus, Failure};
use jd_download::packages::{Package, Packages};
use jd_download::space::Shortage;
use std::error::Error;
use std::fs;
use std::io::Write;
use std::path::Path;
use tempfile::tempdir;

type TestResult = Result<(), Box<dyn Error>>;

struct TestAdapters {
    notifier: RecordingNotifier,
    queue: FakeQueueController,
    mover: ApprovedDestinationMover,
    extractor: LocalArchiveExtractor,
    converter: InertMediaConverter,
    power: InertPowerExecutor,
}

impl TestAdapters {
    fn new(queue: FakeQueueController) -> Self {
        Self {
            notifier: RecordingNotifier::default(),
            queue,
            mover: ApprovedDestinationMover,
            extractor: LocalArchiveExtractor,
            converter: InertMediaConverter::default(),
            power: InertPowerExecutor::default(),
        }
    }

    fn bundle(&mut self) -> AdapterBundle<'_> {
        AdapterBundle {
            notifier: &mut self.notifier,
            queue: &mut self.queue,
            mover: &mut self.mover,
            extractor: &mut self.extractor,
            converter: &mut self.converter,
            power: &mut self.power,
        }
    }
}

fn make_zip(path: &Path, entry_name: &str, contents: &[u8]) -> TestResult {
    let file = fs::File::create(path)?;
    let mut writer = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    writer.start_file(entry_name, options)?;
    writer.write_all(contents)?;
    writer.finish()?;
    Ok(())
}

fn sample_rules(approved_dir: &Path) -> RuleSet {
    let mut ruleset = RuleSet::default();
    ruleset.approved_roots.push(ApprovedRoot {
        alias: String::from("library"),
        path: approved_dir.to_path_buf(),
    });
    ruleset.rules.push(Rule {
        id: String::from("extract-zip"),
        name: String::from("Extract completed ZIPs"),
        enabled: true,
        trigger: TriggerKind::FileCompleted,
        conditions: ConditionSet {
            filename: Some(TextPredicate::new(TextOp::Wildcard, "bundle*.zip")),
            extensions: vec![String::from(".ZIP")],
            size_bytes: Some(SizeBound {
                min_bytes: Some(1),
                max_bytes: Some(1024 * 1024),
            }),
            ..ConditionSet::default()
        },
        actions: vec![
            ActionSpec::ExtractArchive {
                existing: ArchiveExisting::Fail,
                delete_archive: false,
            },
            ActionSpec::MoveToApprovedDestination {
                root_alias: String::from("library"),
                subpath: Some(String::from("archives")),
            },
            ActionSpec::Notify {
                title: String::from("Archive ready"),
                body: String::from("Extracted and filed"),
                urgency: NotificationUrgency::Normal,
            },
        ],
    });
    ruleset.rules.push(Rule {
        id: String::from("disabled-rule"),
        name: String::from("Disabled rule never runs"),
        enabled: false,
        trigger: TriggerKind::FileCompleted,
        conditions: ConditionSet::default(),
        actions: vec![ActionSpec::Notify {
            title: String::from("No"),
            body: String::from("Should not fire"),
            urgency: NotificationUrgency::Low,
        }],
    });
    ruleset.rules.push(Rule {
        id: String::from("convert-media"),
        name: String::from("Convert ready video"),
        enabled: true,
        trigger: TriggerKind::MediaReady,
        conditions: ConditionSet {
            media_kind: Some(MediaKind::Video),
            ..ConditionSet::default()
        },
        actions: vec![ActionSpec::ConvertMediaPreset {
            preset: MediaPreset::RemuxMp4,
        }],
    });
    ruleset
}

fn queue_rules() -> RuleSet {
    let mut ruleset = RuleSet::default();
    ruleset.rules.push(Rule {
        id: String::from("pkg-notify"),
        name: String::from("Notify package finished"),
        enabled: true,
        trigger: TriggerKind::PackageCompleted,
        conditions: ConditionSet {
            package_name: Some(TextPredicate::new(TextOp::Exact, "album-1")),
            ..ConditionSet::default()
        },
        actions: vec![ActionSpec::Notify {
            title: String::from("Package complete"),
            body: String::from("album-1 finished"),
            urgency: NotificationUrgency::Normal,
        }],
    });
    ruleset.rules.push(Rule {
        id: String::from("low-disk-pause"),
        name: String::from("Pause on low disk"),
        enabled: true,
        trigger: TriggerKind::LowDiskSpace,
        conditions: ConditionSet {
            free_bytes_below: Some(1_000_000),
            ..ConditionSet::default()
        },
        actions: vec![ActionSpec::PauseQueue {
            reason: String::from("low disk space"),
        }],
    });
    ruleset
}

#[test]
fn matches_recorded_java_defaults() -> TestResult {
    let fixture_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/event-actions-java.jsonl");
    let raw = fs::read_to_string(&fixture_path)?;
    let mut saw_script_defaults = false;
    let mut saw_shutdown_defaults = false;
    let mut saw_modes = false;

    for line in raw.lines().filter(|l| !l.trim().is_empty()) {
        let value: serde_json::Value = serde_json::from_str(line)?;
        match value["case"].as_str() {
            Some("script_entry_defaults") => {
                saw_script_defaults = true;
                let default_rule = Rule::default();
                assert_eq!(Some(default_rule.enabled), value["enabled"].as_bool());
                assert_eq!(default_rule.trigger, TriggerKind::None);
                assert_eq!(value["trigger"].as_str(), Some("NONE"));
            }
            Some("shutdown_config_defaults") => {
                saw_shutdown_defaults = true;
                let defaults = RuleSet::default().power_consent;
                assert_eq!(Some(defaults.enabled), value["shutdown_active"].as_bool());
                assert_eq!(
                    Some(!defaults.disarm_after_trigger),
                    value["shutdown_active_by_default"].as_bool()
                );
                assert_eq!(
                    Some(u64::from(defaults.default_countdown_secs)),
                    value["countdown_default"].as_u64()
                );
                assert_eq!(value["countdown_min"].as_u64(), Some(5));
                assert_eq!(value["countdown_max"].as_u64(), Some(600));
            }
            Some("shutdown_modes") => {
                saw_modes = true;
                assert_eq!(value["modes"].as_array().map(Vec::len), Some(5));
            }
            _ => {}
        }
    }
    assert!(saw_script_defaults && saw_shutdown_defaults && saw_modes);
    Ok(())
}

#[test]
fn rejects_invalid_schema_paths_and_limits() -> TestResult {
    let bad_schema = RuleSet {
        schema_version: SCHEMA_VERSION + 1,
        ..RuleSet::default()
    };
    assert!(matches!(
        bad_schema.validate(),
        Err(AutomationError::UnsupportedSchema(_))
    ));

    let tmp = tempdir()?;
    let mut traversal = RuleSet::default();
    traversal.approved_roots.push(ApprovedRoot {
        alias: String::from("media"),
        path: tmp.path().to_path_buf(),
    });
    traversal.rules.push(Rule {
        id: String::from("r1"),
        name: String::from("Bad Move"),
        enabled: true,
        trigger: TriggerKind::FileCompleted,
        conditions: ConditionSet::default(),
        actions: vec![ActionSpec::MoveToApprovedDestination {
            root_alias: String::from("media"),
            subpath: Some(String::from("../escape")),
        }],
    });
    assert!(matches!(
        traversal.validate(),
        Err(AutomationError::Validation(_))
    ));

    let mut bad_countdown = RuleSet::default();
    bad_countdown.rules.push(Rule {
        id: String::from("r2"),
        name: String::from("Bad Countdown"),
        enabled: true,
        trigger: TriggerKind::AllWorkDone,
        conditions: ConditionSet::default(),
        actions: vec![ActionSpec::PowerAction {
            mode: PowerMode::Shutdown,
            countdown_secs: 2,
        }],
    });
    assert!(matches!(
        bad_countdown.validate(),
        Err(AutomationError::Validation(_))
    ));

    let mut bad_recursion = RuleSet::default();
    bad_recursion.limits.max_recursion_depth = 10;
    assert!(matches!(
        bad_recursion.validate(),
        Err(AutomationError::Validation(_))
    ));
    Ok(())
}

#[test]
fn predicates_dry_run_and_safe_local_adapters_work_end_to_end() -> TestResult {
    let tmp = tempdir()?;
    let state_dir = tmp.path().join("state");
    let approved_dir = tmp.path().join("approved");
    let download_dir = tmp.path().join("downloads");
    fs::create_dir_all(&approved_dir)?;
    fs::create_dir_all(&download_dir)?;

    let archive_path = download_dir.join("bundle.zip");
    make_zip(&archive_path, "hello.txt", b"safe-archive-content")?;

    let media_path = download_dir.join("clip.mkv");
    fs::write(&media_path, b"synthetic-media-bytes")?;

    let store = AutomationStore::open(&state_dir)?;
    let ruleset = sample_rules(&approved_dir);
    store.save_rules(&ruleset)?;

    let zip_event = AutomationEvent {
        trigger: TriggerKind::FileCompleted,
        dedup_key: String::from("job:100"),
        occurred_at_unix_secs: 1_700_000_000,
        recursion_depth: 0,
        payload: EventPayload {
            job_id: Some(100),
            file_path: Some(archive_path.clone()),
            filename: Some(String::from("bundle.zip")),
            size_bytes: Some(archive_path.metadata()?.len()),
            all_verified_success: true,
            ..EventPayload::default()
        },
    };

    let ledger = store.load_ledger()?;
    let dry = AutomationEngine.dry_run(&ruleset, &ledger, &zip_event, 1_700_000_001);
    assert!(!dry.recursion_blocked);
    assert!(dry.rules[0].matched);
    assert_eq!(dry.rules[0].planned_actions.len(), 3);
    assert_eq!(dry.rules[1].skip_reason, Some(SkipReason::Disabled));
    assert_eq!(dry.rules[2].skip_reason, Some(SkipReason::TriggerMismatch));

    let mut adapters = TestAdapters::new(FakeQueueController::with_state(
        WorkState::verified_idle_success(1),
    ));

    let report =
        AutomationEngine.dispatch(&store, &zip_event, &mut adapters.bundle(), 1_700_000_001)?;
    assert_eq!(report.rules[0].actions.len(), 3);
    for act in &report.rules[0].actions {
        assert!(matches!(act.status, ActionStatus::Succeeded { .. }));
    }
    assert_eq!(adapters.notifier.sent.len(), 1);
    assert!(!archive_path.exists());
    assert!(approved_dir.join("archives/bundle.zip").is_file());
    assert!(download_dir.join("bundle/hello.txt").is_file());
    assert_eq!(report.follow_up_events.len(), 1);
    assert_eq!(report.follow_up_events[0].recursion_depth, 1);

    let dup_report =
        AutomationEngine.dispatch(&store, &zip_event, &mut adapters.bundle(), 1_700_000_005)?;
    assert_eq!(dup_report.rules[0].skipped, Some(SkipReason::Duplicate));

    let media_event = AutomationEvent {
        trigger: TriggerKind::MediaReady,
        dedup_key: String::from("media:200"),
        occurred_at_unix_secs: 1_700_000_010,
        recursion_depth: 0,
        payload: EventPayload {
            file_path: Some(media_path.clone()),
            filename: Some(String::from("clip.mkv")),
            media_kind: Some(MediaKind::Video),
            ..EventPayload::default()
        },
    };
    let media_report =
        AutomationEngine.dispatch(&store, &media_event, &mut adapters.bundle(), 1_700_000_011)?;
    assert!(matches!(
        media_report.rules[2].actions[0].status,
        ActionStatus::Succeeded { .. }
    ));
    assert_eq!(
        adapters.converter.requests,
        vec![(media_path, MediaPreset::RemuxMp4)]
    );
    Ok(())
}

#[test]
fn bounds_recursion_rate_and_recovers_on_restart() -> TestResult {
    let tmp = tempdir()?;
    let store = AutomationStore::open(tmp.path())?;
    let mut ruleset = RuleSet {
        limits: ExecutionLimits {
            max_recursion_depth: 1,
            max_actions_per_event: 8,
            rate_limit_max_fires: 2,
            rate_limit_window_secs: 60,
            dedup_window_secs: 300,
            max_event_staleness_secs: 300,
        },
        ..RuleSet::default()
    };
    ruleset.rules.push(Rule {
        id: String::from("notify-rule"),
        name: String::from("Notify"),
        enabled: true,
        trigger: TriggerKind::FileCompleted,
        conditions: ConditionSet::default(),
        actions: vec![ActionSpec::Notify {
            title: String::from("Done"),
            body: String::from("Completed"),
            urgency: NotificationUrgency::Normal,
        }],
    });
    store.save_rules(&ruleset)?;

    let mut adapters = TestAdapters::new(FakeQueueController::with_state(
        WorkState::verified_idle_success(1),
    ));

    let deep_event = AutomationEvent {
        trigger: TriggerKind::FileCompleted,
        dedup_key: String::from("deep"),
        occurred_at_unix_secs: 1000,
        recursion_depth: 2,
        payload: EventPayload::default(),
    };
    let deep_report =
        AutomationEngine.dispatch(&store, &deep_event, &mut adapters.bundle(), 1000)?;
    assert!(deep_report.recursion_blocked);
    assert_eq!(adapters.notifier.sent.len(), 0);

    for idx in 0..3 {
        let ev = AutomationEvent {
            trigger: TriggerKind::FileCompleted,
            dedup_key: format!("evt-{idx}"),
            occurred_at_unix_secs: 1000 + idx,
            recursion_depth: 0,
            payload: EventPayload::default(),
        };
        let rep = AutomationEngine.dispatch(&store, &ev, &mut adapters.bundle(), 1000 + idx)?;
        if idx < 2 {
            assert_eq!(rep.rules[0].skipped, None);
        } else {
            assert_eq!(rep.rules[0].skipped, Some(SkipReason::RateLimited));
        }
    }
    assert_eq!(adapters.notifier.sent.len(), 2);

    let mut ledger = store.load_ledger()?;
    ledger.pending_power = Some(PersistedPowerState {
        rule_id: String::from("power-rule"),
        mode: PowerMode::Shutdown,
        started_at_unix_secs: 1000,
        countdown_secs: 60,
    });
    store.save_ledger(&ledger)?;

    let recovery = store.recover_on_restart(1200)?;
    assert!(recovery.aborted_pending_power);
    let after = store.load_ledger()?;
    assert!(after.pending_power.is_none());
    assert!(
        after
            .audit_log
            .iter()
            .any(|rec| rec.status == "power_aborted_on_restart")
    );
    Ok(())
}

#[test]
fn power_actions_enforce_consent_verified_success_countdown_and_fail_closed() -> TestResult {
    let tmp = tempdir()?;
    let store = AutomationStore::open(tmp.path())?;
    let mut ruleset = RuleSet::default();
    ruleset.rules.push(Rule {
        id: String::from("power-done"),
        name: String::from("Standby when all work done"),
        enabled: true,
        trigger: TriggerKind::AllWorkDone,
        conditions: ConditionSet {
            require_all_verified_success: true,
            ..ConditionSet::default()
        },
        actions: vec![ActionSpec::PowerAction {
            mode: PowerMode::Standby,
            countdown_secs: 10,
        }],
    });
    store.save_rules(&ruleset)?;

    let ev = |key: &str, ts: u64| AutomationEvent {
        trigger: TriggerKind::AllWorkDone,
        dedup_key: key.to_owned(),
        occurred_at_unix_secs: ts,
        recursion_depth: 0,
        payload: EventPayload {
            all_verified_success: true,
            ..EventPayload::default()
        },
    };

    let mut adapters = TestAdapters::new(FakeQueueController::with_state(
        WorkState::verified_idle_success(2),
    ));
    let blocked_consent =
        AutomationEngine.dispatch(&store, &ev("k1", 2000), &mut adapters.bundle(), 2000)?;
    assert_eq!(
        blocked_consent.rules[0].actions[0].status,
        ActionStatus::PowerBlocked(PowerBlockReason::ConsentDisabled)
    );
    assert_eq!(adapters.power.requested.len(), 0);

    ruleset.power_consent.grant(
        vec![PowerMode::Standby],
        10,
        String::from("user opt-in"),
        2000,
    )?;
    store.save_rules(&ruleset)?;

    adapters.queue = FakeQueueController::uncertain();
    let blocked_uncertain =
        AutomationEngine.dispatch(&store, &ev("k2", 2001), &mut adapters.bundle(), 2001)?;
    assert_eq!(
        blocked_uncertain.rules[0].actions[0].status,
        ActionStatus::PowerBlocked(PowerBlockReason::WorkStateUncertain)
    );

    adapters.queue = FakeQueueController::with_state(WorkState {
        active_extractions: 1,
        ..WorkState::verified_idle_success(2)
    });
    let blocked_ext =
        AutomationEngine.dispatch(&store, &ev("k3", 2002), &mut adapters.bundle(), 2002)?;
    assert_eq!(
        blocked_ext.rules[0].actions[0].status,
        ActionStatus::PowerBlocked(PowerBlockReason::ActiveExtraction)
    );

    adapters.queue = FakeQueueController::with_state(WorkState::verified_idle_success(2));
    let started =
        AutomationEngine.dispatch(&store, &ev("k4", 2005), &mut adapters.bundle(), 2005)?;
    let mut cd = started
        .started_countdowns()
        .pop()
        .ok_or("expected countdown")?;
    assert_eq!(
        AutomationEngine.tick_power_countdown(&store, &mut cd, &mut adapters.bundle(), 2010)?,
        CountdownStatus::Counting { remaining_secs: 5 }
    );
    assert_eq!(adapters.power.requested.len(), 0);

    assert_eq!(
        cd.cancel("user pressed cancel"),
        CountdownStatus::Cancelled(String::from("user pressed cancel"))
    );
    assert_eq!(
        AutomationEngine.tick_power_countdown(&store, &mut cd, &mut adapters.bundle(), 2020)?,
        CountdownStatus::Cancelled(String::from("user pressed cancel"))
    );
    assert_eq!(adapters.power.requested.len(), 0);

    let started2 =
        AutomationEngine.dispatch(&store, &ev("k5", 2030), &mut adapters.bundle(), 2030)?;
    let mut cd2 = started2
        .started_countdowns()
        .pop()
        .ok_or("expected second countdown")?;
    let done =
        AutomationEngine.tick_power_countdown(&store, &mut cd2, &mut adapters.bundle(), 2040)?;
    assert_eq!(done, CountdownStatus::Executed(PowerMode::Standby));
    assert_eq!(adapters.power.requested, vec![PowerMode::Standby]);

    let reloaded = store.load_rules()?;
    assert!(!reloaded.power_consent.enabled);
    Ok(())
}

#[test]
fn scheduler_bridge_fails_closed_on_missed_schedule_and_dedups() -> TestResult {
    let tmp = tempdir()?;
    let store = AutomationStore::open(tmp.path())?;
    let mut adapters = TestAdapters::new(FakeQueueController::with_state(
        WorkState::verified_idle_success(1),
    ));

    let missed = ScheduledActionRequest {
        request_id: String::from("sched-missed"),
        action: ActionSpec::PauseQueue {
            reason: String::from("scheduled quiet hours"),
        },
        scheduled_for_unix_secs: 1000,
        max_staleness_secs: 60,
        context: EventPayload::default(),
    };
    assert_eq!(
        run_scheduled_action(&store, &missed, &mut adapters.bundle(), 1200)?,
        ScheduledActionOutcome::SkippedMissedSchedule { delay_secs: 200 }
    );
    assert_eq!(adapters.queue.paused_reasons.len(), 0);

    let on_time = ScheduledActionRequest {
        request_id: String::from("sched-ok"),
        action: ActionSpec::PauseQueue {
            reason: String::from("quiet hours"),
        },
        scheduled_for_unix_secs: 1200,
        max_staleness_secs: 60,
        context: EventPayload::default(),
    };
    let outcome = run_scheduled_action(&store, &on_time, &mut adapters.bundle(), 1210)?;
    assert!(matches!(
        outcome,
        ScheduledActionOutcome::Executed(ActionStatus::Succeeded { .. })
    ));
    assert_eq!(
        adapters.queue.paused_reasons,
        vec![String::from("quiet hours")]
    );
    assert_eq!(
        run_scheduled_action(&store, &on_time, &mut adapters.bundle(), 1215)?,
        ScheduledActionOutcome::SkippedDuplicate
    );
    Ok(())
}

#[tokio::test]
async fn real_local_queue_events_drive_automation_rules_and_low_disk_pause() -> TestResult {
    let tmp = tempdir()?;
    let state_dir = tmp.path().join("state");
    let download_dir = tmp.path().join("downloads");
    fs::create_dir_all(&download_dir)?;
    fs::create_dir_all(&state_dir)?;

    let catalog = Catalog::open(&state_dir.join("catalog.db")).await?;
    let packages = Packages::open(&state_dir.join("packages.db")).await?;
    let pkg = Package {
        name: String::from("album-1"),
        folder: download_dir.clone(),
        priority: 0,
    };
    packages.add(&pkg).await?;

    let file1 = download_dir.join("part1.bin");
    let file2 = download_dir.join("part2.bin");
    let first_job = catalog
        .add("http://127.0.0.1/part1.bin", &file1, None)
        .await?;
    let second_job = catalog
        .add("http://127.0.0.1/part2.bin", &file2, None)
        .await?;
    packages.bind(first_job.id, &pkg.name).await?;
    packages.bind(second_job.id, &pkg.name).await?;

    let store = AutomationStore::open(&state_dir)?;
    store.save_rules(&queue_rules())?;

    let bus = EventBus::new(16)?;
    let mut sub = bus.subscribe(Cursor::Oldest)?;

    for (job, file, bytes) in [
        (&first_job, &file1, &b"abcd"[..]),
        (&second_job, &file2, &b"efgh"[..]),
    ] {
        catalog
            .transition(job.id, State::Queued, State::Running)
            .await?;
        let attempt = bus.start(job.id, 0, Some(4))?;
        fs::write(file, bytes)?;
        attempt.progress(4)?;
        attempt.finish()?;
        catalog
            .transition(job.id, State::Running, State::Completed)
            .await?;
    }

    let mut bus_finished = 0usize;
    while let Some(ev) = sub.poll()? {
        if let Some(auto_ev) = event_from_bus_event(ev, Some(&first_job), Some(&pkg), 3000) {
            assert_eq!(auto_ev.trigger, TriggerKind::FileCompleted);
            bus_finished += 1;
        }
    }
    assert_eq!(bus_finished, 2);

    let mut tracker = QueueAutomationTracker::default();
    tracker.register_job(first_job.id, Some(&pkg.name));
    tracker.register_job(second_job.id, Some(&pkg.name));

    let mut adapters = TestAdapters::new(FakeQueueController::with_state(
        WorkState::verified_idle_success(2),
    ));

    let evs1 = tracker.record_outcome(&first_job, Some(&pkg.name), State::Completed, None, 3001);
    let evs2 = tracker.record_outcome(&second_job, Some(&pkg.name), State::Completed, None, 3002);
    assert_eq!(evs1.len(), 1);
    assert_eq!(evs2.len(), 2);
    assert_eq!(evs2[1].trigger, TriggerKind::PackageCompleted);

    for ev in evs1.into_iter().chain(evs2) {
        AutomationEngine.dispatch(&store, &ev, &mut adapters.bundle(), 3003)?;
    }
    assert_eq!(adapters.notifier.sent.len(), 1);
    assert_eq!(adapters.notifier.sent[0].title, "Package complete");

    let catalog_list = catalog.list().await?;
    let ws = work_state_from_catalog(
        &catalog_list,
        tracker.completed_in_run(),
        tracker.failed_in_run(),
        0,
        0,
    );
    assert!(ws.all_verified_success);
    assert!(tracker.all_work_done_event("run-1", ws, 3004).is_some());

    let disk_ev = low_disk_event(
        &download_dir,
        Shortage {
            needed: 2_000_000,
            available: 500_000,
        },
        3005,
    );
    AutomationEngine.dispatch(&store, &disk_ev, &mut adapters.bundle(), 3005)?;
    assert_eq!(
        adapters.queue.paused_reasons,
        vec![String::from("low disk space")]
    );

    Ok(())
}

#[test]
fn bus_failure_event_maps_to_transfer_failed() -> TestResult {
    let fail_bus = EventBus::new(4)?;
    let mut fail_sub = fail_bus.subscribe(Cursor::Oldest)?;
    let af = fail_bus.start(JobId(99), 0, Some(10))?;
    af.fail(Failure::Integrity)?;
    let mut saw_fail = false;
    while let Some(ev) = fail_sub.poll()? {
        if let Some(auto_ev) = event_from_bus_event(ev, None, None, 3006) {
            assert_eq!(auto_ev.trigger, TriggerKind::TransferFailed);
            saw_fail = true;
        }
    }
    assert!(saw_fail);
    Ok(())
}
