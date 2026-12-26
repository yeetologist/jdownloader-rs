use jd_download::{
    catalog::{Catalog, State},
    checkpoint::JobId,
    live_queue::{LiveQueueStore, PackageMoveOp, Priority},
    package_ops::{
        self, DeleteMode, DeleteOptions, DestinationDisposition, DestinationOptions,
        DestinationPolicy, Error, JobMetricSample, JobMetricState, aggregate_metrics,
    },
    packages::{Package, Packages},
};
use std::{fs, time::Duration};
use tempfile::tempdir;

#[test]
fn aggregate_metrics_matches_java_file_package_view_semantics() {
    let samples = vec![
        JobMetricSample {
            state: JobMetricState::Running,
            done_bytes: 500,
            total_bytes: Some(1_000),
            speed_bps: 100,
        },
        JobMetricSample {
            state: JobMetricState::Running,
            done_bytes: 200,
            total_bytes: Some(1_200),
            speed_bps: 50,
        },
        JobMetricSample {
            state: JobMetricState::Queued,
            done_bytes: 0,
            total_bytes: Some(800),
            speed_bps: 0,
        },
    ];
    let metrics = aggregate_metrics(&samples);
    assert_eq!(metrics.total_jobs, 3);
    assert_eq!(metrics.active_jobs, 2);
    assert_eq!(metrics.queued_jobs, 1);
    assert_eq!(metrics.done_bytes, 700);
    assert_eq!(metrics.total_bytes, 3_000);
    assert!(!metrics.has_unknown_size);
    assert_eq!(metrics.speed_bps, 150);
    assert_eq!(metrics.progress_permille, Some(233));
    assert_eq!(metrics.eta_secs, Some(20));

    let unknown = vec![
        JobMetricSample {
            state: JobMetricState::Running,
            done_bytes: 100,
            total_bytes: None,
            speed_bps: 100,
        },
        JobMetricSample {
            state: JobMetricState::Running,
            done_bytes: 100,
            total_bytes: Some(200),
            speed_bps: 100,
        },
    ];
    let unknown_metrics = aggregate_metrics(&unknown);
    assert!(unknown_metrics.has_unknown_size);
    assert_eq!(unknown_metrics.eta_secs, None);

    let done = vec![
        JobMetricSample {
            state: JobMetricState::Completed,
            done_bytes: 100,
            total_bytes: Some(100),
            speed_bps: 0,
        },
        JobMetricSample {
            state: JobMetricState::Completed,
            done_bytes: 0,
            total_bytes: None,
            speed_bps: 0,
        },
    ];
    let done_metrics = aggregate_metrics(&done);
    assert_eq!(done_metrics.progress_permille, Some(1000));
    assert_eq!(done_metrics.eta_secs, None);
}

#[tokio::test]
async fn package_tree_rename_priority_order_merge_split_and_split_by_host() {
    let dir = tempdir().unwrap();
    let state = dir.path().join("state");
    let out = dir.path().join("downloads");
    fs::create_dir_all(&state).unwrap();
    fs::create_dir_all(&out).unwrap();

    let packages = Packages::open(&state.join("packages.db")).await.unwrap();
    let catalog = Catalog::open(&state.join("catalog.db")).await.unwrap();
    let live_db = state.join("live_queue.db");
    let _ = LiveQueueStore::open(&live_db).await.unwrap();

    packages
        .add(&Package {
            name: "Alpha".into(),
            folder: out.clone(),
            priority: 0,
        })
        .await
        .unwrap();
    packages
        .add(&Package {
            name: "Beta".into(),
            folder: out.clone(),
            priority: 1,
        })
        .await
        .unwrap();

    let j1 = catalog
        .add("https://one.example/a.bin", &out.join("a.bin"), None)
        .await
        .unwrap();
    let j2 = catalog
        .add("https://two.example/b.bin", &out.join("b.bin"), None)
        .await
        .unwrap();
    let j3 = catalog
        .add("https://one.example/c.bin", &out.join("c.bin"), None)
        .await
        .unwrap();

    package_ops::assign_jobs_to_package(&packages, Some(&live_db), &[j1.id, j2.id], "Alpha")
        .await
        .unwrap();
    package_ops::assign_jobs_to_package(&packages, Some(&live_db), &[j3.id], "Beta")
        .await
        .unwrap();

    package_ops::move_packages_order(&packages, &live_db, &["Alpha".into()], &PackageMoveOp::Top)
        .await
        .unwrap();
    let tree = package_ops::build_tree(&packages, &catalog, Some(&live_db))
        .await
        .unwrap();
    assert_eq!(tree.packages[0].name, "Alpha");
    assert_eq!(tree.packages[1].name, "Beta");

    package_ops::rename_package_immediate(&packages, Some(&live_db), "Alpha", "Renamed")
        .await
        .unwrap();
    package_ops::set_package_priority_immediate(
        &packages,
        Some(&live_db),
        &["Renamed".into()],
        Priority::Highest,
    )
    .await
    .unwrap();
    let tree = package_ops::build_tree(&packages, &catalog, Some(&live_db))
        .await
        .unwrap();
    assert_eq!(tree.packages[0].name, "Renamed");
    assert_eq!(tree.packages[0].priority, 3);
    assert_eq!(tree.packages[0].jobs, vec![j1.id.0, j2.id.0]);

    let moved =
        package_ops::merge_packages_now(&packages, Some(&live_db), &["Beta".into()], "Renamed")
            .await
            .unwrap();
    assert_eq!(moved, 1);

    let split_moved =
        package_ops::split_package_now(&packages, Some(&live_db), "Renamed", &[j3.id], "SplitOut")
            .await
            .unwrap();
    assert_eq!(split_moved, 1);

    let created =
        package_ops::split_package_by_host(&packages, &catalog, Some(&live_db), "Renamed")
            .await
            .unwrap();
    assert_eq!(created.len(), 2);
    assert!(created.iter().any(|n| n == "Renamed - one.example"));
    assert!(created.iter().any(|n| n == "Renamed - two.example"));
}

#[tokio::test]
async fn destination_preview_pending_only_conflicts_and_safe_migration_guards() {
    let dir = tempdir().unwrap();
    let state = dir.path().join("state");
    let out1 = dir.path().join("out1");
    let out2 = dir.path().join("out2");
    fs::create_dir_all(&state).unwrap();
    fs::create_dir_all(&out1).unwrap();
    fs::create_dir_all(&out2).unwrap();

    let packages = Packages::open(&state.join("packages.db")).await.unwrap();
    let catalog = Catalog::open(&state.join("catalog.db")).await.unwrap();

    packages
        .add(&Package {
            name: "Media".into(),
            folder: out1.clone(),
            priority: 0,
        })
        .await
        .unwrap();

    let queued = catalog
        .add("https://a.test/queued.bin", &out1.join("queued.bin"), None)
        .await
        .unwrap();
    let paused = catalog
        .add("https://a.test/paused.bin", &out1.join("paused.bin"), None)
        .await
        .unwrap();
    let running = catalog
        .add(
            "https://a.test/running.bin",
            &out1.join("running.bin"),
            None,
        )
        .await
        .unwrap();
    catalog
        .transition(paused.id, State::Queued, State::Paused)
        .await
        .unwrap();
    catalog
        .transition(running.id, State::Queued, State::Running)
        .await
        .unwrap();

    packages.bind(queued.id, "Media").await.unwrap();
    packages.bind(paused.id, "Media").await.unwrap();
    packages.bind(running.id, "Media").await.unwrap();

    let plan = package_ops::preview_destination(
        &state,
        &packages,
        &catalog,
        &["Media".into()],
        &out2,
        DestinationPolicy::PendingOnly,
    )
    .await
    .unwrap();
    assert_eq!(plan.movable, 1);
    assert_eq!(plan.skipped_paused, 1);
    assert_eq!(plan.skipped_active, 1);
    assert_eq!(plan.conflicts, 0);

    let report = package_ops::apply_destination(
        &state,
        &packages,
        &catalog,
        None,
        &["Media".into()],
        &out2,
        DestinationOptions {
            policy: DestinationPolicy::PendingOnly,
            pause_timeout: Duration::from_millis(200),
        },
    )
    .await
    .unwrap();
    assert_eq!(report.pending_moved, 1);
    assert_eq!(report.partials_migrated, 0);
    assert_eq!(report.skipped_active, 1);
    assert_eq!(report.skipped_paused, 1);

    let jobs = catalog.list().await.unwrap();
    assert_eq!(jobs[0].output, out2.join("queued.bin"));
    assert_eq!(jobs[1].output, out1.join("paused.bin"));
    assert_eq!(jobs[2].output, out1.join("running.bin"));

    verify_destination_guards(&state, &packages, &catalog, running.id, dir.path())
        .await
        .unwrap();
}

async fn verify_destination_guards(
    state: &std::path::Path,
    packages: &Packages,
    catalog: &Catalog,
    running_id: JobId,
    base: &std::path::Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let timeout_res = package_ops::apply_destination(
        state,
        packages,
        catalog,
        None,
        &["Media".into()],
        &base.join("out3"),
        DestinationOptions {
            policy: DestinationPolicy::SafePauseAndMigrate,
            pause_timeout: Duration::from_millis(120),
        },
    )
    .await;
    assert_eq!(timeout_res, Err(Error::PauseTimeout(running_id.0)));

    let out_conflict = base.join("out_conflict");
    fs::create_dir_all(&out_conflict)?;
    fs::write(out_conflict.join("queued.bin"), b"existing")?;
    let conflict_plan = package_ops::preview_destination(
        state,
        packages,
        catalog,
        &["Media".into()],
        &out_conflict,
        DestinationPolicy::PendingOnly,
    )
    .await?;
    assert_eq!(conflict_plan.conflicts, 1);
    assert!(matches!(
        conflict_plan.entries[0].disposition,
        DestinationDisposition::Conflict { .. }
    ));

    let conflict_res = package_ops::apply_destination(
        state,
        packages,
        catalog,
        None,
        &["Media".into()],
        &out_conflict,
        DestinationOptions {
            policy: DestinationPolicy::PendingOnly,
            pause_timeout: Duration::from_millis(100),
        },
    )
    .await;
    assert!(matches!(conflict_res, Err(Error::DestinationConflict(_))));
    Ok(())
}

#[tokio::test]
async fn cancel_and_delete_require_separate_confirmations_and_refuse_active_jobs() {
    let dir = tempdir().unwrap();
    let state = dir.path().join("state");
    let out = dir.path().join("out");
    fs::create_dir_all(&state).unwrap();
    fs::create_dir_all(&out).unwrap();

    let packages = Packages::open(&state.join("packages.db")).await.unwrap();
    let catalog = Catalog::open(&state.join("catalog.db")).await.unwrap();

    packages
        .add(&Package {
            name: "Pack".into(),
            folder: out.clone(),
            priority: 0,
        })
        .await
        .unwrap();
    let job = catalog
        .add("https://a.test/file.bin", &out.join("file.bin"), None)
        .await
        .unwrap();
    packages.bind(job.id, "Pack").await.unwrap();
    catalog
        .transition(job.id, State::Queued, State::Running)
        .await
        .unwrap();

    assert_eq!(
        package_ops::cancel_packages(&state, &packages, &catalog, None, &["Pack".into()], false)
            .await
            .unwrap_err(),
        Error::ConfirmationRequired
    );
    assert_eq!(
        package_ops::delete_packages(
            &state,
            &packages,
            &catalog,
            None,
            &["Pack".into()],
            DeleteOptions {
                mode: DeleteMode::PackageAndJobs,
                confirmed: false,
                confirm_files: false,
            },
        )
        .await
        .unwrap_err(),
        Error::ConfirmationRequired
    );
    assert_eq!(
        package_ops::delete_packages(
            &state,
            &packages,
            &catalog,
            None,
            &["Pack".into()],
            DeleteOptions {
                mode: DeleteMode::PackageJobsAndFiles,
                confirmed: true,
                confirm_files: false,
            },
        )
        .await
        .unwrap_err(),
        Error::FileDeletionConfirmationRequired
    );
    assert_eq!(
        package_ops::delete_packages(
            &state,
            &packages,
            &catalog,
            None,
            &["Pack".into()],
            DeleteOptions {
                mode: DeleteMode::PackageAndJobs,
                confirmed: true,
                confirm_files: false,
            },
        )
        .await
        .unwrap_err(),
        Error::ActiveJobRefused(job.id.0)
    );

    verify_confirmed_file_delete(&state, &packages, &catalog, &job)
        .await
        .unwrap();
}

async fn verify_confirmed_file_delete(
    state: &std::path::Path,
    packages: &Packages,
    catalog: &Catalog,
    job: &jd_download::catalog::Job,
) -> Result<(), Box<dyn std::error::Error>> {
    catalog
        .transition(job.id, State::Running, State::Completed)
        .await?;
    fs::write(&job.output, b"payload")?;
    let report = package_ops::delete_packages(
        state,
        packages,
        catalog,
        None,
        &["Pack".into()],
        DeleteOptions {
            mode: DeleteMode::PackageJobsAndFiles,
            confirmed: true,
            confirm_files: true,
        },
    )
    .await?;
    assert_eq!(report.packages_removed, 1);
    assert_eq!(report.jobs_removed, 1);
    assert_eq!(report.files_deleted, 1);
    assert!(!job.output.exists());
    assert_eq!(packages.list().await?.len(), 0);
    assert_eq!(catalog.list().await?.len(), 0);
    Ok(())
}

#[tokio::test]
async fn large_package_tree_membership_is_consistent() {
    let dir = tempdir().unwrap();
    let state = dir.path().join("state");
    let out = dir.path().join("out");
    fs::create_dir_all(&state).unwrap();
    fs::create_dir_all(&out).unwrap();

    let packages = Packages::open(&state.join("packages.db")).await.unwrap();
    let catalog = Catalog::open(&state.join("catalog.db")).await.unwrap();

    for p in 0..20 {
        packages
            .add(&Package {
                name: format!("Pkg-{p:02}"),
                folder: out.clone(),
                priority: p % 3,
            })
            .await
            .unwrap();
    }
    for i in 0..500usize {
        let job = catalog
            .add(
                &format!("https://host.test/file-{i}.bin"),
                &out.join(format!("file-{i}.bin")),
                None,
            )
            .await
            .unwrap();
        packages
            .bind(JobId(job.id.0), &format!("Pkg-{:02}", i % 20))
            .await
            .unwrap();
    }
    let tree = package_ops::build_tree(&packages, &catalog, None)
        .await
        .unwrap();
    assert_eq!(tree.packages.len(), 20);
    assert_eq!(tree.unassigned, Vec::<u64>::new());
    let total_members: usize = tree.packages.iter().map(|p| p.jobs.len()).sum();
    assert_eq!(total_members, 500);
}
