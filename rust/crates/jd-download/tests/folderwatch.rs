use chrono::{Duration, TimeZone, Utc};
use jd_download::{
    folderwatch::{
        Error, FileFormat, ImportJob, ImportOutcome, ImportStatus, JobImporter, JobPriority,
        TriState, WatchRoot, WatchRootSpec, WatchStore, parse_content,
    },
    schedule::{Clock, ManualClock},
};
use std::{fs, path::Path};
use tempfile::tempdir;

#[derive(Default)]
struct RecordingImporter {
    imported_batches: Vec<Vec<ImportJob>>,
    fail_next: bool,
}

impl JobImporter for RecordingImporter {
    fn import_jobs(
        &mut self,
        _root: &WatchRoot,
        _source_path: &Path,
        jobs: &[ImportJob],
    ) -> impl std::future::Future<Output = Result<ImportOutcome, String>> {
        if self.fail_next {
            self.fail_next = false;
            return std::future::ready(Err("simulated queue error".to_owned()));
        }
        let count: usize = jobs.iter().map(|j| j.urls.len()).sum();
        self.imported_batches.push(jobs.to_vec());
        std::future::ready(Ok(ImportOutcome {
            imported_count: count,
            skipped_duplicates: 0,
            diagnostics: format!("imported {count} url(s)"),
        }))
    }
}

#[test]
fn parses_java_crawljob_property_and_reports_unsupported_options() {
    let sample = r#"
# Java explain.txt compatible sample
->NEW ENTRY<-
   chunks=4
   extractPasswords=["Password1","Password2"]
   enabled=null
   text=https://example.test/archive.bin
   packageName=MyPackageName
   autoStart=TRUE
   extractAfterDownload=UNSET
   downloadFolder=null
   priority=HIGH
   forcedStart=FALSE
   downloadPassword=secret
   filename=renamed.bin
   overwritePackagizerEnabled=false
   setBeforePackagizerEnabled=true
   comment=hello
   autoConfirm=TRUE
   deepAnalyseEnabled=false
   addOfflineLink=true
   customUnknownFlag=xyz

->NEW ENTRY<-
   text=https://example.test/second.bin
   priority=LOWEST

text=https://example.test/dup-key-split.bin
"#;
    let parsed = parse_content(FileFormat::CrawlJob, sample, 100).unwrap();
    assert_eq!(parsed.jobs.len(), 3);
    assert_eq!(
        parsed.jobs[0].urls,
        vec!["https://example.test/archive.bin"]
    );
    assert_eq!(
        parsed.jobs[0].package_name.as_deref(),
        Some("MyPackageName")
    );
    assert_eq!(parsed.jobs[0].filename.as_deref(), Some("renamed.bin"));
    assert_eq!(parsed.jobs[0].chunks, Some(4));
    assert_eq!(parsed.jobs[0].priority, Some(JobPriority::High));
    assert_eq!(parsed.jobs[0].auto_start, TriState::True);
    assert_eq!(parsed.jobs[0].forced_start, TriState::False);
    assert_eq!(parsed.jobs[0].enabled, TriState::Unset);
    assert_eq!(parsed.jobs[1].priority, Some(JobPriority::Lowest));
    assert_eq!(
        parsed.jobs[2].urls,
        vec!["https://example.test/dup-key-split.bin"]
    );

    let keys: Vec<&str> = parsed.unsupported.iter().map(|u| u.key.as_str()).collect();
    assert!(keys.contains(&"extractPasswords"));
    assert!(keys.contains(&"extractAfterDownload"));
    assert!(keys.contains(&"downloadPassword"));
    assert!(keys.contains(&"overwritePackagizerEnabled"));
    assert!(keys.contains(&"deepAnalyseEnabled"));
    assert!(keys.contains(&"customUnknownFlag"));
}

#[test]
fn parses_crawljob_json_resttext_and_rejects_traversal() {
    let json_crawljob = r#"[
        {"text": "https://example.test/a.bin", "packageName": "PkgA", "autoStart": "TRUE"},
        {"urls": ["https://example.test/b.bin"], "priority": "HIGHER"}
    ]"#;
    let parsed = parse_content(FileFormat::CrawlJob, json_crawljob, 100).unwrap();
    assert_eq!(parsed.jobs.len(), 2);
    assert_eq!(parsed.jobs[0].package_name.as_deref(), Some("PkgA"));
    assert_eq!(parsed.jobs[1].priority, Some(JobPriority::Higher));

    let rest =
        "packageName=RestPkg\nresttext=https://example.test/r1.bin\nhttps://example.test/r2.bin\n";
    let parsed_rest = parse_content(FileFormat::CrawlJob, rest, 100).unwrap();
    assert_eq!(parsed_rest.jobs.len(), 1);
    assert_eq!(parsed_rest.jobs[0].urls.len(), 2);

    let traversal = "text=https://example.test/a.bin\ndownloadFolder=/tmp/../etc\n";
    assert!(matches!(
        parse_content(FileFormat::CrawlJob, traversal, 100),
        Err(Error::ParseFailed(_))
    ));

    let bad_cred = "https://user:pass@example.test/a.bin\n";
    assert!(matches!(
        parse_content(FileFormat::Urls, bad_cred, 100),
        Err(Error::ParseFailed(_))
    ));
}

#[tokio::test]
async fn stability_dedup_processed_move_and_rejected_retention() {
    let dir = tempdir().unwrap();
    let watch_dir = dir.path().join("watch");
    let processed_dir = dir.path().join("processed");
    fs::create_dir_all(&watch_dir).unwrap();

    let clock = ManualClock::new(Utc.with_ymd_and_hms(2026, 6, 1, 12, 0, 0).unwrap());
    let db = dir.path().join("folderwatch.db");
    let store = WatchStore::open(&db).await.unwrap();

    let mut spec = WatchRootSpec::new(watch_dir.clone());
    spec.processed_dir = Some(processed_dir.clone());
    spec.stability_secs = 5;
    spec.max_file_bytes = 2048;
    store.add_root(spec, clock.now()).await.unwrap();

    let good = watch_dir.join("batch.urls");
    fs::write(&good, "# comment\nhttps://example.test/one.bin\n").unwrap();
    let script = watch_dir.join("evil.sh");
    fs::write(&script, "#!/bin/sh\necho nope\n").unwrap();
    let bad_json = watch_dir.join("broken.json");
    fs::write(&bad_json, "{not valid json").unwrap();
    let oversized = watch_dir.join("huge.txt");
    fs::write(&oversized, "a".repeat(3000)).unwrap();

    let mut importer = RecordingImporter::default();
    let r1 = store.scan(&clock, &mut importer).await.unwrap();
    assert_eq!(r1.imported.len(), 0);
    assert_eq!(r1.pending_stability, 2);
    assert_eq!(r1.rejected.len(), 2);
    assert!(script.exists());
    assert!(oversized.exists());

    clock.advance(Duration::seconds(6));
    let r2 = store.scan(&clock, &mut importer).await.unwrap();
    assert_eq!(r2.imported.len(), 1);
    assert_eq!(r2.imported[0].imported_count, 1);
    assert!(!good.exists());
    assert!(processed_dir.join("batch.urls").exists());

    assert_eq!(r2.rejected.len(), 1);
    assert_eq!(r2.rejected[0].status, ImportStatus::Rejected);
    assert!(bad_json.exists());
    assert!(!processed_dir.join("broken.json").exists());

    fs::write(
        watch_dir.join("batch.urls"),
        "# comment\nhttps://example.test/one.bin\n",
    )
    .unwrap();
    let reopened = WatchStore::open(&db).await.unwrap();
    clock.advance(Duration::seconds(1));
    let r3 = reopened.scan(&clock, &mut importer).await.unwrap();
    assert_eq!(r3.pending_stability, 1);

    clock.advance(Duration::seconds(6));
    let r4 = reopened.scan(&clock, &mut importer).await.unwrap();
    assert_eq!(r4.imported.len(), 0);
    assert_eq!(r4.deduplicated, 1);
    assert_eq!(importer.imported_batches.len(), 1);
    assert!(processed_dir.join("batch.urls.1").exists());
}

#[cfg(unix)]
#[tokio::test]
async fn rejects_symlink_root_and_symlink_entry() {
    use std::os::unix::fs::symlink;

    let dir = tempdir().unwrap();
    let real_dir = dir.path().join("real");
    let link_dir = dir.path().join("link-root");
    fs::create_dir_all(&real_dir).unwrap();
    symlink(&real_dir, &link_dir).unwrap();

    let clock = ManualClock::new(Utc.with_ymd_and_hms(2026, 6, 1, 12, 0, 0).unwrap());
    let store = WatchStore::open(&dir.path().join("fw.db")).await.unwrap();
    assert_eq!(
        store
            .add_root(WatchRootSpec::new(link_dir), clock.now())
            .await
            .unwrap_err(),
        Error::SymlinkRejected
    );

    let mut spec = WatchRootSpec::new(real_dir.clone());
    spec.stability_secs = 0;
    store.add_root(spec, clock.now()).await.unwrap();

    let outside = dir.path().join("outside.urls");
    fs::write(&outside, "https://example.test/leak.bin\n").unwrap();
    let link_file = real_dir.join("sneaky.urls");
    symlink(&outside, &link_file).unwrap();

    let mut importer = RecordingImporter::default();
    let report = store.scan(&clock, &mut importer).await.unwrap();
    assert_eq!(report.imported.len(), 0);
    assert_eq!(report.rejected.len(), 1);
    assert!(report.rejected[0].diagnostics.contains("symlink"));
    assert!(link_file.symlink_metadata().is_ok());
}

#[tokio::test]
async fn migrates_v1_roots_as_direct_queue_and_rejects_self_loops() {
    use jd_download::folderwatch::ImportMode;
    use turso::Builder;

    let dir = tempdir().unwrap();
    let db_path = dir.path().join("folderwatch.db");
    let legacy_root = dir.path().join("legacy_watch");
    let new_root = dir.path().join("new_watch");
    let dest_dir = dir.path().join("dest");
    fs::create_dir_all(&legacy_root).unwrap();
    fs::create_dir_all(&new_root).unwrap();
    fs::create_dir_all(&dest_dir).unwrap();

    let db = Builder::new_local(db_path.to_str().unwrap())
        .build()
        .await
        .unwrap();
    let conn = db.connect().unwrap();
    conn.execute(
        "CREATE TABLE watch_roots (id INTEGER PRIMARY KEY AUTOINCREMENT, path TEXT NOT NULL UNIQUE, enabled INTEGER NOT NULL, processed_dir TEXT, stability_secs INTEGER NOT NULL, max_file_bytes INTEGER NOT NULL, max_entries INTEGER NOT NULL, created_at TEXT NOT NULL)",
        (),
    )
    .await
    .unwrap();
    let legacy_canon = legacy_root.canonicalize().unwrap();
    conn.execute(
        "INSERT INTO watch_roots (path, enabled, processed_dir, stability_secs, max_file_bytes, max_entries, created_at) VALUES (?, 1, NULL, 2, 1048576, 1000, '2026-07-01T00:00:00Z')",
        [legacy_canon.to_str().unwrap().to_owned()],
    )
    .await
    .unwrap();
    drop(conn);
    drop(db);

    let store = WatchStore::open(&db_path).await.unwrap();
    let roots = store.list_roots().await.unwrap();
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0].import_mode, ImportMode::DirectQueue);
    assert_eq!(roots[0].destination_dir, None);

    let mut bad_spec = WatchRootSpec::new(new_root.clone());
    bad_spec.destination_dir = Some(new_root.join("sub"));
    assert_eq!(
        store.add_root(bad_spec, Utc::now()).await,
        Err(Error::SelfLoopRejected)
    );

    let mut good_spec = WatchRootSpec::new(new_root.clone());
    good_spec.destination_dir = Some(dest_dir.clone());
    let created = store.add_root(good_spec, Utc::now()).await.unwrap();
    assert_eq!(created.import_mode, ImportMode::LinkGrabber);
    assert_eq!(created.destination_dir.as_deref(), Some(dest_dir.as_path()));

    store
        .set_import_mode(roots[0].id, ImportMode::LinkGrabber)
        .await
        .unwrap();
    assert_eq!(
        store.get_root(roots[0].id).await.unwrap().import_mode,
        ImportMode::LinkGrabber
    );

    store
        .record_staged_destination(
            "http://127.0.0.1:9/a.bin",
            created.id,
            Some(&dest_dir),
            Some("Pkg"),
            Some(1),
            Utc::now(),
        )
        .await
        .unwrap();
    let staged = store
        .staged_destination("http://127.0.0.1:9/a.bin")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(staged.destination_dir.as_deref(), Some(dest_dir.as_path()));
    assert_eq!(staged.package_name.as_deref(), Some("Pkg"));
    store
        .clear_staged_destination("http://127.0.0.1:9/a.bin")
        .await
        .unwrap();
    assert!(
        store
            .staged_destination("http://127.0.0.1:9/a.bin")
            .await
            .unwrap()
            .is_none()
    );
}
