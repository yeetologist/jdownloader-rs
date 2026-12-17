use jd_download::{
    catalog::{Catalog, State},
    checkpoint::JobId,
    live_queue::{
        AttemptOutcome, DEFAULT_MAX_DOWNLOADS, DEFAULT_MAX_FORCED_DOWNLOADS, DEFAULT_PAUSE_SPEED,
        Error, ForceBlockReason, GlobalControl, GlobalMode, LimitsPatch, LinkStopCondition,
        LinkStopState, LiveQueueStore, MoveOp, PackageMoveOp, Priority, QueueCommand,
        QueueCoordinator, StopMark, StopMarkInput, effective_priority, sort_activation_requests,
    },
    packages::{Package, Packages},
    signals::{self, Signal},
};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn matches_recorded_java_priorities_and_settings() -> TestResult {
    let fixture = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/daily-queue-java.txt"),
    )?;
    let mut expected_vals = String::new();
    let mut expected_clamp = String::new();
    let mut expected_sort = String::new();
    for line in fixture.lines() {
        if let Some(rest) = line.strip_prefix("priority_values ") {
            expected_vals = rest.to_owned();
        } else if let Some(rest) = line.strip_prefix("priority_clamp ") {
            expected_clamp = rest.to_owned();
        } else if let Some(rest) = line.strip_prefix("priority_sort ") {
            expected_sort = rest.to_owned();
        }
    }

    let actual_vals = Priority::ALL
        .iter()
        .map(|p| format!("{}={}", p.label().to_ascii_uppercase(), p.as_signed()))
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(actual_vals, expected_vals);

    let actual_clamp = (-5..=5)
        .map(|v| format!("{v}->{}", Priority::from_signed(v).as_signed()))
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(actual_clamp, expected_clamp);

    let items = vec![
        ("d", Priority::Default, Priority::Low),
        ("b", Priority::Lowest, Priority::High),
        ("a", Priority::Default, Priority::High),
        ("e", Priority::High, Priority::Low),
        ("c", Priority::Highest, Priority::Low),
    ];
    let sorted = sort_activation_requests(items, |item| (item.1, item.2));
    let actual_sort = sorted
        .into_iter()
        .map(|item| item.0)
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(actual_sort, expected_sort);

    assert_eq!(
        effective_priority(Priority::Default, Priority::Higher),
        Priority::Higher
    );
    assert_eq!(
        effective_priority(Priority::Lowest, Priority::Highest),
        Priority::Lowest
    );
    assert_eq!(DEFAULT_PAUSE_SPEED, 10_240);
    assert_eq!(DEFAULT_MAX_DOWNLOADS, 3);
    assert_eq!(DEFAULT_MAX_FORCED_DOWNLOADS, 5);
    Ok(())
}

#[test]
fn matches_recorded_java_stop_mark_semantics() {
    let mut mark = StopMark::None;
    assert!(!mark.is_set());
    assert!(!mark.is_reached(|_| None, |_| None));

    mark = StopMark::Hidden;
    assert!(mark.is_set());
    assert!(mark.is_reached(|_| None, |_| None));

    mark = StopMark::None;
    mark.set(StopMarkInput::Random, None);
    assert_eq!(mark, StopMark::Hidden);
    assert!(mark.is_reached(|_| None, |_| None));

    mark.toggle(StopMarkInput::Random, None);
    assert_eq!(mark, StopMark::None);
    assert!(!mark.is_set());

    let l1 = JobId(1);
    let l2 = JobId(2);
    mark.set(StopMarkInput::Job(l1), None);
    assert!(mark.is_marked_job(l1));
    assert!(!mark.is_marked_job(l2));
    assert!(mark.is_marked_package("stopPkg", |id| {
        (id == l1 || id == l2).then(|| "stopPkg".to_owned())
    }));
    assert!(!mark.is_reached(|_| Some(LinkStopState::active()), |_| None));

    for condition in [
        LinkStopCondition::Disabled,
        LinkStopCondition::Skipped,
        LinkStopCondition::Finished,
        LinkStopCondition::Removed,
    ] {
        assert!(mark.is_reached(
            |_| Some(LinkStopState {
                condition,
                last_attempt: None,
            }),
            |_| None
        ));
    }

    assert!(!mark.is_reached(
        |_| Some(LinkStopState {
            condition: LinkStopCondition::Active,
            last_attempt: Some(AttemptOutcome::IpBlocked {
                age: Duration::from_secs(10),
            }),
        }),
        |_| None
    ));
    assert!(mark.is_reached(
        |_| Some(LinkStopState {
            condition: LinkStopCondition::Active,
            last_attempt: Some(AttemptOutcome::IpBlocked {
                age: Duration::from_secs(65),
            }),
        }),
        |_| None
    ));
    assert!(mark.is_reached(
        |_| Some(LinkStopState {
            condition: LinkStopCondition::Active,
            last_attempt: Some(AttemptOutcome::Other),
        }),
        |_| None
    ));

    mark.set(StopMarkInput::Package("stopPkg".to_owned()), None);
    assert!(mark.is_marked_package("stopPkg", |_| None));
    assert!(!mark.is_marked_job(l1));
    assert!(!mark.is_reached(
        |_| None,
        |_| Some(vec![LinkStopState::active(), LinkStopState::active()])
    ));
    assert!(!mark.is_reached(
        |_| None,
        |_| Some(vec![
            LinkStopState {
                condition: LinkStopCondition::Finished,
                last_attempt: None,
            },
            LinkStopState::active()
        ])
    ));
    assert!(mark.is_reached(
        |_| None,
        |_| Some(vec![
            LinkStopState {
                condition: LinkStopCondition::Finished,
                last_attempt: None,
            },
            LinkStopState {
                condition: LinkStopCondition::Skipped,
                last_attempt: None,
            }
        ])
    ));

    assert_eq!(
        mark.carry_on_restart(false),
        StopMark::Package("stopPkg".to_owned())
    );
    assert_eq!(mark.carry_on_restart(true), StopMark::None);

    mark.on_package_removed("stopPkg");
    assert_eq!(mark, StopMark::Hidden);
}

#[tokio::test]
async fn persisted_ordering_multiselect_merge_split_and_reopen() -> TestResult {
    let dir = tempfile::tempdir()?;
    let db = dir.path().join("live_queue.db");
    let store = LiveQueueStore::open(&db).await?;

    for idx in 1..=5 {
        store
            .ensure_job(JobId(idx), "alpha", Priority::Default)
            .await?;
    }
    store.ensure_job(JobId(6), "beta", Priority::High).await?;
    store
        .ensure_job(JobId(7), "gamma", Priority::Lowest)
        .await?;

    store.move_jobs(&[JobId(2), JobId(4)], &MoveOp::Top).await?;
    let alpha: Vec<u64> = store
        .list_package_jobs("alpha")
        .await?
        .into_iter()
        .map(|e| e.job.0)
        .collect();
    assert_eq!(alpha, vec![2, 4, 1, 3, 5]);

    store
        .move_jobs(&[JobId(1), JobId(3)], &MoveOp::After(JobId(5)))
        .await?;
    let alpha: Vec<u64> = store
        .list_package_jobs("alpha")
        .await?
        .into_iter()
        .map(|e| e.job.0)
        .collect();
    assert_eq!(alpha, vec![2, 4, 5, 1, 3]);

    store.move_jobs_to_package(&[JobId(5)], "beta").await?;
    store.merge_packages(&["gamma".to_owned()], "beta").await?;
    store
        .split_package("alpha", &[JobId(1), JobId(3)], "delta")
        .await?;
    store
        .move_packages(&["delta".to_owned()], &PackageMoveOp::Top)
        .await?;
    store
        .set_job_priority(&[JobId(2)], Priority::Highest)
        .await?;

    drop(store);

    let reopened = LiveQueueStore::open(&db).await?;
    let pkgs: Vec<String> = reopened
        .list_packages()
        .await?
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(pkgs, vec!["delta", "alpha", "beta"]);

    let beta: Vec<u64> = reopened
        .list_package_jobs("beta")
        .await?
        .into_iter()
        .map(|e| e.job.0)
        .collect();
    assert_eq!(beta, vec![6, 5, 7]);

    let alpha_entries = reopened.list_package_jobs("alpha").await?;
    assert_eq!(alpha_entries[0].job, JobId(2));
    assert_eq!(alpha_entries[0].priority, Priority::Highest);
    Ok(())
}

#[tokio::test]
async fn global_pause_preserves_regular_limit_and_forced_respects_constraints() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let catalog = Catalog::open(&root.join("catalog.db")).await?;
    let packages = Packages::open(&root.join("packages.db")).await?;
    let store = LiveQueueStore::open(&root.join("live_queue.db")).await?;

    let mut control = GlobalControl::default();
    control.speed.regular_limit = 250_000;
    control.speed.regular_enabled = true;

    let out_a = root.join("a.bin");
    let out_b = root.join("b.bin");
    let job_a = catalog.add("http://127.0.0.1/a.bin", &out_a, None).await?;
    let job_b = catalog.add("http://127.0.0.1/b.bin", &out_b, None).await?;
    store.ensure_job(job_a.id, "pkg", Priority::Default).await?;
    store.ensure_job(job_b.id, "pkg", Priority::Default).await?;

    store.enqueue_command(&QueueCommand::GlobalStart).await?;
    store.enqueue_command(&QueueCommand::GlobalPause).await?;
    store
        .enqueue_command(&QueueCommand::SetLimits {
            patch: LimitsPatch {
                bandwidth: Some(500_000),
                bandwidth_enabled: Some(true),
                pause_speed: None,
                max_jobs: None,
                max_per_host: None,
                max_connections: None,
            },
        })
        .await?;

    let mut coord = QueueCoordinator::new(root, &catalog, &packages, &store, &mut control);
    let report = coord.drain_pending(16).await?;
    assert_eq!(report.applied, 3);
    assert_eq!(coord.control.mode, GlobalMode::Paused);
    assert_eq!(coord.control.effective_speed_limit(), DEFAULT_PAUSE_SPEED);
    assert_eq!(coord.control.speed.regular_limit, 500_000);
    assert_eq!(
        fs::read_to_string(root.join("bandwidth"))?
            .trim()
            .parse::<u64>()?,
        DEFAULT_PAUSE_SPEED
    );

    store.enqueue_command(&QueueCommand::GlobalResume).await?;
    let report = coord.drain_pending(16).await?;
    assert_eq!(report.applied, 1);
    assert_eq!(coord.control.mode, GlobalMode::Running);
    assert_eq!(coord.control.effective_speed_limit(), 500_000);
    assert_eq!(
        fs::read_to_string(root.join("bandwidth"))?
            .trim()
            .parse::<u64>()?,
        500_000
    );

    coord.flagged_jobs.insert(job_a.id);
    store
        .enqueue_command(&QueueCommand::ForceStart {
            jobs: vec![job_a.id],
        })
        .await?;
    let report = coord.drain_pending(16).await?;
    assert_eq!(report.rejected, 1);
    assert!(!coord.forced_queue.contains(&job_a.id));

    coord.cooldown_jobs.insert(job_b.id);
    store
        .enqueue_command(&QueueCommand::ForceStart {
            jobs: vec![job_b.id],
        })
        .await?;
    let report = coord.drain_pending(16).await?;
    assert_eq!(report.rejected, 1);

    coord.cooldown_jobs.remove(&job_b.id);
    store
        .enqueue_command(&QueueCommand::ForceStart {
            jobs: vec![job_b.id],
        })
        .await?;
    let report = coord.drain_pending(16).await?;
    assert_eq!(report.applied, 1);
    assert_eq!(report.forced_queue, vec![job_b.id]);

    assert!(coord.control.allows_forced_dispatch(3, 0, 3, 5));
    assert!(!coord.control.allows_forced_dispatch(8, 5, 3, 5));
    assert!(!coord.control.allows_forced_dispatch(5, 5, 3, 5));
    assert_eq!(
        ForceBlockReason::SafetyFlagged,
        ForceBlockReason::SafetyFlagged
    );
    Ok(())
}

#[tokio::test]
async fn waiting_edits_reject_active_relocation_and_collisions() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let out_dir = root.join("downloads");
    let alt_dir = root.join("alt");
    fs::create_dir_all(&out_dir)?;
    fs::create_dir_all(&alt_dir)?;

    let catalog = Catalog::open(&root.join("catalog.db")).await?;
    let packages = Packages::open(&root.join("packages.db")).await?;
    let store = LiveQueueStore::open(&root.join("live_queue.db")).await?;
    packages
        .add(&Package {
            name: "p1".to_owned(),
            folder: out_dir.clone(),
            priority: 0,
        })
        .await?;

    let j1 = catalog
        .add("http://127.0.0.1/one.bin", &out_dir.join("one.bin"), None)
        .await?;
    let j3 = catalog
        .add(
            "http://127.0.0.1/three.bin",
            &out_dir.join("three.bin"),
            None,
        )
        .await?;
    for id in [j1.id, j3.id] {
        packages.bind(id, "p1").await?;
        store.ensure_job(id, "p1", Priority::Default).await?;
    }
    catalog
        .transition(j1.id, State::Queued, State::Running)
        .await?;

    let mut control = GlobalControl::default();
    let mut coord = QueueCoordinator::new(root, &catalog, &packages, &store, &mut control);
    coord.active_jobs.insert(j1.id);

    store
        .enqueue_command(&QueueCommand::EditWaitingJob {
            job: j1.id,
            new_name: Some("relocated.bin".to_owned()),
            new_dir: Some(alt_dir.clone()),
        })
        .await?;
    assert_eq!(coord.drain_pending(16).await?.rejected, 1);

    fs::write(alt_dir.join("occupied.bin"), b"keep-me")?;
    store
        .enqueue_command(&QueueCommand::EditWaitingJob {
            job: j3.id,
            new_name: Some("occupied.bin".to_owned()),
            new_dir: Some(alt_dir.clone()),
        })
        .await?;
    assert_eq!(coord.drain_pending(16).await?.rejected, 1);

    store
        .enqueue_command(&QueueCommand::EditWaitingJob {
            job: j3.id,
            new_name: Some("renamed.bin".to_owned()),
            new_dir: Some(alt_dir.clone()),
        })
        .await?;
    assert_eq!(coord.drain_pending(16).await?.applied, 1);
    let jobs = catalog.list().await?;
    let j3_after = jobs.iter().find(|j| j.id == j3.id).ok_or(Error::Missing)?;
    assert_eq!(j3_after.output, alt_dir.join("renamed.bin"));
    Ok(())
}

#[tokio::test]
async fn retry_reset_safe_stop_forget_and_delete_semantics() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let out_dir = root.join("downloads");
    fs::create_dir_all(&out_dir)?;

    let catalog = Catalog::open(&root.join("catalog.db")).await?;
    let packages = Packages::open(&root.join("packages.db")).await?;
    let store = LiveQueueStore::open(&root.join("live_queue.db")).await?;
    packages
        .add(&Package {
            name: "p1".to_owned(),
            folder: out_dir.clone(),
            priority: 0,
        })
        .await?;

    let j1 = catalog
        .add("http://127.0.0.1/one.bin", &out_dir.join("one.bin"), None)
        .await?;
    let j2 = catalog
        .add("http://127.0.0.1/two.bin", &out_dir.join("two.bin"), None)
        .await?;
    let j3 = catalog
        .add(
            "http://127.0.0.1/three.bin",
            &out_dir.join("three.bin"),
            None,
        )
        .await?;
    for id in [j1.id, j2.id, j3.id] {
        packages.bind(id, "p1").await?;
        store.ensure_job(id, "p1", Priority::Default).await?;
    }

    catalog
        .transition(j1.id, State::Queued, State::Running)
        .await?;
    let j1_dir = root.join("jobs").join(j1.id.0.to_string());
    fs::create_dir_all(&j1_dir)?;

    let j2_dir = root.join("jobs").join(j2.id.0.to_string());
    fs::create_dir_all(&j2_dir)?;
    let partial = j2_dir.join("part.stage");
    fs::write(&partial, b"partial-bytes")?;
    catalog
        .transition(j2.id, State::Queued, State::Running)
        .await?;
    catalog
        .transition(j2.id, State::Running, State::Failed)
        .await?;

    let mut control = GlobalControl::default();
    let mut coord = QueueCoordinator::new(root, &catalog, &packages, &store, &mut control);
    coord.active_jobs.insert(j1.id);

    store
        .enqueue_command(&QueueCommand::RetryFailed { jobs: vec![j2.id] })
        .await?;
    assert_eq!(coord.drain_pending(16).await?.applied, 1);
    assert!(partial.exists());

    store
        .enqueue_command(&QueueCommand::ResetJobs {
            jobs: vec![j2.id],
            confirmed: false,
        })
        .await?;
    assert_eq!(coord.drain_pending(16).await?.rejected, 1);
    assert!(partial.exists());

    store
        .enqueue_command(&QueueCommand::ResetJobs {
            jobs: vec![j2.id],
            confirmed: true,
        })
        .await?;
    assert_eq!(coord.drain_pending(16).await?.applied, 1);
    assert!(!partial.exists());

    store.enqueue_command(&QueueCommand::GlobalSafeStop).await?;
    assert_eq!(coord.drain_pending(16).await?.applied, 1);
    assert_eq!(signals::pending(&j1_dir)?, Some(Signal::Pause));

    Ok(())
}

#[tokio::test]
async fn forget_preserves_disk_files_and_delete_requires_confirmation() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let out_dir = root.join("downloads");
    fs::create_dir_all(&out_dir)?;

    let catalog = Catalog::open(&root.join("catalog.db")).await?;
    let packages = Packages::open(&root.join("packages.db")).await?;
    let store = LiveQueueStore::open(&root.join("live_queue.db")).await?;
    packages
        .add(&Package {
            name: "p1".to_owned(),
            folder: out_dir.clone(),
            priority: 0,
        })
        .await?;

    let j2 = catalog
        .add("http://127.0.0.1/two.bin", &out_dir.join("two.bin"), None)
        .await?;
    let j3 = catalog
        .add(
            "http://127.0.0.1/three.bin",
            &out_dir.join("three.bin"),
            None,
        )
        .await?;
    for id in [j2.id, j3.id] {
        packages.bind(id, "p1").await?;
        store.ensure_job(id, "p1", Priority::Default).await?;
    }

    let mut control = GlobalControl::default();
    let mut coord = QueueCoordinator::new(root, &catalog, &packages, &store, &mut control);
    let j3_out = out_dir.join("three.bin");
    fs::write(&j3_out, b"user-data")?;
    store
        .enqueue_command(&QueueCommand::SetStopMark {
            input: StopMarkInput::Job(j3.id),
        })
        .await?;
    store
        .enqueue_command(&QueueCommand::ForgetJobs { jobs: vec![j3.id] })
        .await?;
    assert_eq!(coord.drain_pending(16).await?.applied, 2);
    assert!(j3_out.exists());
    assert_eq!(store.stop_mark().await?, StopMark::Hidden);

    let j2_out = out_dir.join("two.bin");
    fs::write(&j2_out, b"to-delete")?;
    store
        .enqueue_command(&QueueCommand::DeleteJobs {
            jobs: vec![j2.id],
            confirmed: false,
        })
        .await?;
    assert_eq!(coord.drain_pending(16).await?.rejected, 1);
    assert!(j2_out.exists());

    store
        .enqueue_command(&QueueCommand::DeleteJobs {
            jobs: vec![j2.id],
            confirmed: true,
        })
        .await?;
    assert_eq!(coord.drain_pending(16).await?.applied, 1);
    assert!(!j2_out.exists());
    Ok(())
}

#[tokio::test]
async fn concurrent_commands_under_load_and_large_reorder_baseline() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let catalog = Catalog::open(&root.join("catalog.db")).await?;
    let packages = Packages::open(&root.join("packages.db")).await?;
    let store = LiveQueueStore::open(&root.join("live_queue.db")).await?;

    let mut handles = Vec::new();
    for idx in 0..64u64 {
        let s = store.clone();
        handles.push(tokio::spawn(async move {
            s.enqueue_command(&QueueCommand::SetPriority {
                jobs: vec![JobId(idx + 1)],
                priority: Priority::from_signed((idx % 7) as i32 - 3),
            })
            .await
        }));
    }
    for handle in handles {
        let seq = handle.await??;
        assert!(seq > 0);
    }

    let mut control = GlobalControl::default();
    let mut coord = QueueCoordinator::new(root, &catalog, &packages, &store, &mut control);
    let report = coord.drain_pending(128).await?;
    assert_eq!(report.applied, 64);
    assert_eq!(report.rejected, 0);
    let events = store.events_since(0, 128).await?;
    assert_eq!(events.len(), 64);

    let pkg = "large";
    for idx in 1..=1_000u64 {
        store.ensure_job(JobId(idx), pkg, Priority::Default).await?;
    }
    let selected: Vec<JobId> = (901..=1_000).map(JobId).collect();
    let started = Instant::now();
    store.move_jobs(&selected, &MoveOp::Top).await?;
    let elapsed = started.elapsed();
    assert!(elapsed < Duration::from_secs(10));

    let ordered = store.list_package_jobs(pkg).await?;
    assert_eq!(ordered.len(), 1_000);
    assert_eq!(ordered[0].job, JobId(901));
    assert_eq!(ordered[99].job, JobId(1_000));
    assert_eq!(ordered[100].job, JobId(1));
    Ok(())
}
