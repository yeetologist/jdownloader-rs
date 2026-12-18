use chrono::{DateTime, Duration, TimeZone, Utc};
use jd_download::schedule::{
    ActionDispatcher, ActiveWindow, Clock, DispatchOutcome, DstAmbiguousPolicy, DstGapPolicy,
    DstPolicy, Error, ManualClock, MissedRunPolicy, RunStatus, ScheduleAction, ScheduleEntry,
    ScheduleSpec, ScheduleStore, Trigger, Weekday,
};
use tempfile::tempdir;

#[derive(Default)]
struct RecordingDispatcher {
    events: Vec<(u64, String, ScheduleAction, bool)>,
    fail_next: bool,
}

impl ActionDispatcher for RecordingDispatcher {
    fn dispatch(
        &mut self,
        entry: &ScheduleEntry,
        due: &jd_download::schedule::DueRun,
    ) -> impl std::future::Future<Output = Result<DispatchOutcome, String>> {
        self.events.push((
            entry.id,
            due.slot_key.clone(),
            entry.action.clone(),
            due.was_missed,
        ));
        if self.fail_next {
            self.fail_next = false;
            return std::future::ready(Err("simulated failure".to_owned()));
        }
        std::future::ready(Ok(DispatchOutcome {
            detail: "ok".to_owned(),
        }))
    }
}

fn utc(y: i32, m: u32, d: u32, hh: u32, mm: u32, ss: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(y, m, d, hh, mm, ss).unwrap()
}

fn base_spec(name: &str, trigger: Trigger, action: ScheduleAction) -> ScheduleSpec {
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
async fn once_interval_and_restart_dedup() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("schedules.db");
    let clock = ManualClock::new(utc(2026, 5, 1, 10, 0, 0));
    let store = ScheduleStore::open(&db).await.unwrap();

    let once = store
        .add(
            base_spec(
                "one-shot",
                Trigger::Once {
                    at_utc: utc(2026, 5, 1, 10, 5, 0),
                },
                ScheduleAction::StartQueue,
            ),
            clock.now(),
        )
        .await
        .unwrap();

    let interval = store
        .add(
            base_spec(
                "every-5m",
                Trigger::Interval {
                    start_utc: utc(2026, 5, 1, 10, 10, 0),
                    every_secs: 300,
                },
                ScheduleAction::SetSpeedLimit {
                    bytes_per_second: 512_000,
                    job_id: None,
                },
            ),
            clock.now(),
        )
        .await
        .unwrap();

    let mut dispatcher = RecordingDispatcher::default();

    assert_eq!(
        store
            .tick(&clock, "boot-1", &mut dispatcher)
            .await
            .unwrap()
            .len(),
        0
    );

    clock.set(utc(2026, 5, 1, 10, 5, 10));
    let runs = store.tick(&clock, "boot-1", &mut dispatcher).await.unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].schedule_id, once.id);
    assert_eq!(runs[0].status, RunStatus::Succeeded);

    clock.set(utc(2026, 5, 1, 10, 5, 20));
    let reopened = ScheduleStore::open(&db).await.unwrap();
    assert_eq!(
        reopened
            .tick(&clock, "boot-2", &mut dispatcher)
            .await
            .unwrap()
            .len(),
        0
    );

    clock.set(utc(2026, 5, 1, 10, 10, 5));
    let runs = reopened
        .tick(&clock, "boot-2", &mut dispatcher)
        .await
        .unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].schedule_id, interval.id);
    assert_eq!(runs[0].slot_key, "interval:0");

    clock.set(utc(2026, 5, 1, 10, 15, 0));
    let runs = reopened
        .tick(&clock, "boot-2", &mut dispatcher)
        .await
        .unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].slot_key, "interval:1");

    assert_eq!(dispatcher.events.len(), 3);
}

#[tokio::test]
async fn startup_trigger_fires_once_per_boot_and_respects_window() {
    let dir = tempdir().unwrap();
    let store = ScheduleStore::open(&dir.path().join("schedules.db"))
        .await
        .unwrap();
    let clock = ManualClock::new(utc(2026, 5, 1, 21, 0, 0));

    let mut spec = base_spec(
        "night-startup",
        Trigger::Startup,
        ScheduleAction::ResumeQueue,
    );
    spec.window = Some(ActiveWindow {
        start_hour: 22,
        start_minute: 0,
        end_hour: 6,
        end_minute: 0,
        days: None,
    });
    store.add(spec, clock.now()).await.unwrap();

    let mut dispatcher = RecordingDispatcher::default();
    assert_eq!(
        store
            .tick(&clock, "boot-a", &mut dispatcher)
            .await
            .unwrap()
            .len(),
        0
    );

    clock.set(utc(2026, 5, 1, 22, 30, 0));
    let r1 = store.tick(&clock, "boot-a", &mut dispatcher).await.unwrap();
    assert_eq!(r1.len(), 1);
    assert_eq!(r1[0].slot_key, "startup:boot-a");

    clock.set(utc(2026, 5, 1, 22, 35, 0));
    assert_eq!(
        store
            .tick(&clock, "boot-a", &mut dispatcher)
            .await
            .unwrap()
            .len(),
        0
    );

    clock.set(utc(2026, 5, 2, 2, 0, 0));
    let r2 = store.tick(&clock, "boot-b", &mut dispatcher).await.unwrap();
    assert_eq!(r2.len(), 1);
    assert_eq!(r2[0].slot_key, "startup:boot-b");
}

#[tokio::test]
async fn dst_spring_forward_and_fall_back_policies() {
    let dir = tempdir().unwrap();
    let store = ScheduleStore::open(&dir.path().join("schedules.db"))
        .await
        .unwrap();
    let clock = ManualClock::new(utc(2026, 3, 8, 5, 0, 0));

    let mut next_valid = base_spec(
        "ny-spring-next",
        Trigger::Daily {
            hour: 2,
            minute: 30,
        },
        ScheduleAction::StartQueue,
    );
    next_valid.timezone = "America/New_York".to_owned();
    next_valid.dst = DstPolicy {
        gap: DstGapPolicy::NextValid,
        ambiguous: DstAmbiguousPolicy::Earliest,
    };
    let next_entry = store.add(next_valid, clock.now()).await.unwrap();

    let mut skip_gap = base_spec(
        "ny-spring-skip",
        Trigger::Daily {
            hour: 2,
            minute: 30,
        },
        ScheduleAction::PauseQueue,
    );
    skip_gap.timezone = "America/New_York".to_owned();
    skip_gap.dst = DstPolicy {
        gap: DstGapPolicy::Skip,
        ambiguous: DstAmbiguousPolicy::Earliest,
    };
    store.add(skip_gap, clock.now()).await.unwrap();

    let mut dispatcher = RecordingDispatcher::default();
    clock.set(utc(2026, 3, 8, 7, 0, 10));
    let runs = store
        .tick(&clock, "boot-dst", &mut dispatcher)
        .await
        .unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].schedule_id, next_entry.id);
    assert_eq!(runs[0].scheduled_at, utc(2026, 3, 8, 7, 0, 0));

    let clock_fb = ManualClock::new(utc(2026, 11, 1, 4, 0, 0));
    let store_fb = ScheduleStore::open(&dir.path().join("fb.db"))
        .await
        .unwrap();

    let mut earliest = base_spec(
        "ny-fall-earliest",
        Trigger::Daily {
            hour: 1,
            minute: 30,
        },
        ScheduleAction::StartQueue,
    );
    earliest.timezone = "America/New_York".to_owned();
    earliest.dst = DstPolicy {
        gap: DstGapPolicy::NextValid,
        ambiguous: DstAmbiguousPolicy::Earliest,
    };
    let e_id = store_fb.add(earliest, clock_fb.now()).await.unwrap().id;

    let mut latest = base_spec(
        "ny-fall-latest",
        Trigger::Daily {
            hour: 1,
            minute: 30,
        },
        ScheduleAction::StopQueue,
    );
    latest.timezone = "America/New_York".to_owned();
    latest.dst = DstPolicy {
        gap: DstGapPolicy::NextValid,
        ambiguous: DstAmbiguousPolicy::Latest,
    };
    let l_id = store_fb.add(latest, clock_fb.now()).await.unwrap().id;

    let mut disp_fb = RecordingDispatcher::default();
    clock_fb.set(utc(2026, 11, 1, 5, 30, 5));
    let r1 = store_fb
        .tick(&clock_fb, "boot-fb", &mut disp_fb)
        .await
        .unwrap();
    assert_eq!(r1.len(), 1);
    assert_eq!(r1[0].schedule_id, e_id);

    clock_fb.set(utc(2026, 11, 1, 6, 30, 5));
    let r2 = store_fb
        .tick(&clock_fb, "boot-fb", &mut disp_fb)
        .await
        .unwrap();
    assert_eq!(r2.len(), 1);
    assert_eq!(r2[0].schedule_id, l_id);

    clock_fb.set(utc(2026, 11, 1, 6, 30, 30));
    assert_eq!(
        store_fb
            .tick(&clock_fb, "boot-fb", &mut disp_fb)
            .await
            .unwrap()
            .len(),
        0
    );
}

#[tokio::test]
async fn missed_run_policies_and_weekly_filter() {
    let dir = tempdir().unwrap();
    let store = ScheduleStore::open(&dir.path().join("missed.db"))
        .await
        .unwrap();
    let clock = ManualClock::new(utc(2026, 5, 4, 8, 0, 0));

    let mut skip_spec = base_spec(
        "weekday-skip",
        Trigger::Weekly {
            days: vec![Weekday::Monday, Weekday::Wednesday],
            hour: 9,
            minute: 0,
        },
        ScheduleAction::PauseQueue,
    );
    skip_spec.missed = MissedRunPolicy::Skip;
    store.add(skip_spec, clock.now()).await.unwrap();

    let mut catchup_spec = base_spec(
        "weekday-catchup",
        Trigger::Weekly {
            days: vec![Weekday::Monday, Weekday::Wednesday],
            hour: 9,
            minute: 0,
        },
        ScheduleAction::StartQueue,
    );
    catchup_spec.missed = MissedRunPolicy::RunOnceIfMissed {
        max_delay_secs: Some(7200),
    };
    let catchup = store.add(catchup_spec, clock.now()).await.unwrap();

    let mut expired_spec = base_spec(
        "weekday-expired",
        Trigger::Weekly {
            days: vec![Weekday::Monday],
            hour: 9,
            minute: 0,
        },
        ScheduleAction::StopQueue,
    );
    expired_spec.missed = MissedRunPolicy::RunOnceIfMissed {
        max_delay_secs: Some(600),
    };
    store.add(expired_spec, clock.now()).await.unwrap();

    let mut dispatcher = RecordingDispatcher::default();
    clock.set(utc(2026, 5, 4, 10, 0, 0));
    let runs = store.tick(&clock, "boot-m", &mut dispatcher).await.unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].schedule_id, catchup.id);
    assert!(dispatcher.events[0].3);

    clock.advance(Duration::seconds(-3600));
    assert_eq!(
        store
            .tick(&clock, "boot-m", &mut dispatcher)
            .await
            .unwrap()
            .len(),
        0
    );
}

#[tokio::test]
async fn validation_rejects_bad_timezone_and_zero_interval() {
    let dir = tempdir().unwrap();
    let store = ScheduleStore::open(&dir.path().join("val.db"))
        .await
        .unwrap();
    let now = utc(2026, 5, 1, 0, 0, 0);

    let mut bad_tz = base_spec("bad-tz", Trigger::Startup, ScheduleAction::StartQueue);
    bad_tz.timezone = "Mars/Olympus".to_owned();
    assert_eq!(
        store.add(bad_tz, now).await.unwrap_err(),
        Error::InvalidTimezone
    );

    let zero_int = base_spec(
        "zero-int",
        Trigger::Interval {
            start_utc: now,
            every_secs: 0,
        },
        ScheduleAction::StartQueue,
    );
    assert_eq!(
        store.add(zero_int, now).await.unwrap_err(),
        Error::InvalidTrigger
    );
}

#[tokio::test]
async fn computes_next_run_and_loads_speed_profiles() {
    use jd_download::schedule::{
        SPEED_PROFILES_FILE, SpeedProfile, SpeedProfileFile, find_profile, next_run_at,
    };

    let dir = tempdir().unwrap();
    let store = ScheduleStore::open(&dir.path().join("schedules.db"))
        .await
        .unwrap();
    let now = Utc.with_ymd_and_hms(2026, 3, 8, 6, 30, 0).unwrap();

    let daily = store
        .add(
            ScheduleSpec {
                name: "ny-dst".to_owned(),
                enabled: true,
                trigger: Trigger::Daily {
                    hour: 2,
                    minute: 30,
                },
                timezone: "America/New_York".to_owned(),
                dst: DstPolicy {
                    gap: DstGapPolicy::NextValid,
                    ambiguous: DstAmbiguousPolicy::Earliest,
                },
                window: None,
                missed: MissedRunPolicy::Skip,
                action: ScheduleAction::ApplySpeedProfile {
                    profile_name: "Night".to_owned(),
                },
            },
            now,
        )
        .await
        .unwrap();
    let next = next_run_at(&daily, now).unwrap();
    assert_eq!(next, Utc.with_ymd_and_hms(2026, 3, 8, 7, 0, 0).unwrap());

    store.set_enabled(daily.id, false).await.unwrap();
    let disabled = store.get(daily.id).await.unwrap();
    assert!(next_run_at(&disabled, now).is_none());

    let profile_file = SpeedProfileFile {
        version: 1,
        profiles: vec![SpeedProfile {
            name: "Night".to_owned(),
            global_limit_bps: Some(1_000_000),
            max_jobs: Some(99),
            per_host: Some(50),
            connections: Some(32),
        }],
    };
    std::fs::write(
        dir.path().join(SPEED_PROFILES_FILE),
        serde_json::to_vec_pretty(&profile_file).unwrap(),
    )
    .unwrap();
    let found = find_profile(dir.path(), "night").unwrap();
    assert_eq!(found.max_jobs, Some(40));
    assert_eq!(found.per_host, Some(40));
    assert_eq!(found.connections, Some(16));
}
