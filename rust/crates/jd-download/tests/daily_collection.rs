use jd_download::{
    catalog::Catalog,
    collection::{
        AutoConfirmMode, AvailabilityStatus, CollectedLink, ExtractionPref, FileCategory,
        LinkOrigin, MediaMetadata, MediaPreset, OverrideField, Priority, ProviderKind, SizeInfo,
        TrustState,
        clipboard::{
            AutoConfirmCountdown, AutoConfirmState, ClipboardError, ClipboardMonitor,
            ClipboardPollOutcome, CollectionPrefs, MetadataChecker, MetadataProber, ProbeOutcome,
            SuspendMode, SyntheticClipboard, extract_links_from_mixed,
        },
        conditions::{RuleConditions, SizeCondition, TextCondition, TextOp},
        engine::{FilterDecision, Pass, RuleEngine},
        rules::{DenyFilterRule, PackagizerAction, PackagizerRule, RuleSet},
        store::{BulkEdit, CURRENT_SCHEMA_VERSION, DuplicateScope, GrabberStore},
    },
    packages::Packages,
};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use std::{
    error::Error,
    future::Future,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Instant,
};
use tempfile::tempdir;

struct CountingProber {
    calls: Arc<AtomicUsize>,
    max_in_flight: Arc<AtomicUsize>,
    in_flight: Arc<AtomicUsize>,
}

impl MetadataProber for CountingProber {
    fn probe(
        &self,
        url: &str,
        _provider: ProviderKind,
        _token: &CancelToken,
    ) -> Pin<Box<dyn Future<Output = ProbeOutcome> + Send + '_>> {
        let calls = Arc::clone(&self.calls);
        let in_flight = Arc::clone(&self.in_flight);
        let max_in_flight = Arc::clone(&self.max_in_flight);
        let url_owned = url.to_owned();
        Box::pin(async move {
            calls.fetch_add(1, Ordering::SeqCst);
            let now = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            max_in_flight.fetch_max(now, Ordering::SeqCst);
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            in_flight.fetch_sub(1, Ordering::SeqCst);
            let is_thumb = url_owned.contains("thumb");
            ProbeOutcome {
                status: AvailabilityStatus::Online,
                size: if is_thumb {
                    SizeInfo::Verified(1024)
                } else {
                    SizeInfo::Estimated(10_485_760)
                },
                filename: None,
                provider_folder: None,
                trust: Some(TrustState::Trusted),
            }
        })
    }
}

fn sample_workflow_rules() -> Result<RuleSet, Box<dyn Error>> {
    let mut rules = RuleSet::default();
    rules.add_packagizer(PackagizerRule {
        id: "pkg-archives".into(),
        name: "Group Archives".into(),
        enabled: true,
        stop_after_this_rule: false,
        conditions: RuleConditions {
            category: Some(FileCategory::Archive),
            ..RuleConditions::default()
        },
        action: PackagizerAction {
            package_name: Some("MyArchives".into()),
            priority: Some(Priority::High),
            extraction: Some(ExtractionPref::Enable),
            auto_confirm: Some(true),
            ..PackagizerAction::default()
        },
    })?;
    rules.add_deny_filter(DenyFilterRule {
        id: "deny-small".into(),
        name: "Small files".into(),
        enabled: true,
        conditions: RuleConditions {
            size: Some(SizeCondition::Max { bytes: 2048 }),
            ..RuleConditions::default()
        },
    })?;
    Ok(rules)
}

fn sample_workflow_links() -> Result<Vec<CollectedLink>, Box<dyn Error>> {
    let mut l1 = CollectedLink::from_url(
        &Url::parse("https://files.example.test/release.zip")?,
        LinkOrigin::ManualPaste,
    )?;
    l1.size = SizeInfo::Verified(50_000);
    l1.status = AvailabilityStatus::Online;
    l1.trust = TrustState::Trusted;

    let mut l2_small = CollectedLink::from_url(
        &Url::parse("https://files.example.test/tiny.txt")?,
        LinkOrigin::ManualPaste,
    )?;
    l2_small.size = SizeInfo::Verified(512);
    l2_small.status = AvailabilityStatus::Online;

    let mut media_1080 = CollectedLink::from_url(
        &Url::parse("https://media.example.test/watch?v=abc123")?,
        LinkOrigin::ManualPaste,
    )?;
    media_1080.filename = Some("video_1080p.mp4".into());
    media_1080.media = MediaMetadata {
        resolution_height: Some(1080),
        duration_secs: Some(300),
        creator: Some("ChannelA".into()),
        playlist: Some("Season1".into()),
        variant_key: Some("1080p-mp4".into()),
    };

    let mut media_audio = media_1080.clone();
    media_audio.filename = Some("video_audio.opus".into());
    media_audio.media.variant_key = Some("audio-opus".into());

    Ok(vec![l1.clone(), l1, l2_small, media_1080, media_audio])
}

fn build_fifty_rules() -> Result<RuleSet, Box<dyn Error>> {
    let mut rules = RuleSet::default();
    for i in 0..40 {
        rules.add_packagizer(PackagizerRule {
            id: format!("pkg-rule-{i}"),
            name: format!("Rule {i}"),
            enabled: true,
            stop_after_this_rule: false,
            conditions: RuleConditions {
                filename: Some(TextCondition::new(
                    TextOp::Wildcard,
                    format!("*batch_{i}_*"),
                )),
                ..RuleConditions::default()
            },
            action: PackagizerAction {
                package_name: Some(format!("Group-{i}")),
                priority: Some(Priority::High),
                ..PackagizerAction::default()
            },
        })?;
    }
    for i in 0..10 {
        rules.add_deny_filter(DenyFilterRule {
            id: format!("deny-rule-{i}"),
            name: format!("Deny {i}"),
            enabled: true,
            conditions: RuleConditions {
                filename: Some(TextCondition::new(TextOp::Contains, format!("blocked_{i}"))),
                ..RuleConditions::default()
            },
        })?;
    }
    Ok(rules)
}

#[test]
fn clipboard_opt_in_suspend_restricted_and_mixed_extraction() {
    let mut prefs = CollectionPrefs::default();
    assert!(!prefs.clipboard_enabled);
    assert!(!prefs.auto_confirm_enabled);

    let mut monitor = ClipboardMonitor::new();
    let mut source = SyntheticClipboard::new();
    source.push_text("https://files.example.test/a.zip");
    assert_eq!(
        monitor.poll(&mut source, &prefs, 1_000),
        ClipboardPollOutcome::Disabled
    );

    prefs.clipboard_enabled = true;
    prefs.suspend = SuspendMode::suspend_minutes(1_000, 5);
    assert_eq!(
        monitor.poll(&mut source, &prefs, 1_000 + 60_000),
        ClipboardPollOutcome::Suspended
    );

    prefs.suspend = SuspendMode::UntilRestart;
    assert_eq!(
        monitor.poll(&mut source, &prefs, 10_000_000),
        ClipboardPollOutcome::Suspended
    );
    assert!(prefs.after_restart().clipboard_listening(10_000_000));

    let mut perm = prefs.clone();
    perm.suspend = SuspendMode::Permanent;
    assert!(!perm.after_restart().clipboard_listening(u64::MAX - 1));

    let mut source = SyntheticClipboard::new();
    let mixed = "Check: <a href=\"https://gofile.io/d/AbCdEf\">share</a> \
        https://bunkr.cr/a/Alb123 \
        https://media.example.test/watch?v=vid42&token=SECRET \
        https://user:pass@secret.test/a.bin unrelated text";
    source.push_text(mixed);
    source.push_text(mixed);
    source.push_text("just plain notes without links");
    source.push_error(ClipboardError::Restricted);

    let active = CollectionPrefs {
        clipboard_enabled: true,
        ..CollectionPrefs::default()
    };
    let ClipboardPollOutcome::Extracted(links) = monitor.poll(&mut source, &active, 5_000) else {
        panic!("expected extracted links");
    };
    assert_eq!(links.len(), 3);
    assert!(links.iter().any(|l| l.provider == ProviderKind::GoFile));
    assert!(links.iter().any(|l| l.provider == ProviderKind::Bunkr));
    assert!(links.iter().any(|l| l.provider == ProviderKind::Media));
    for link in &links {
        assert!(!link.sanitized_url.contains("SECRET"));
        assert!(!link.sanitized_url.contains("pass"));
    }

    assert_eq!(
        monitor.poll(&mut source, &active, 5_100),
        ClipboardPollOutcome::UnchangedOrDuplicateEvent
    );
    assert_eq!(
        monitor.poll(&mut source, &active, 5_200),
        ClipboardPollOutcome::IgnoredUnrelatedText
    );
    assert_eq!(
        monitor.poll(&mut source, &active, 5_300),
        ClipboardPollOutcome::RestrictedFallback
    );
}

#[tokio::test]
async fn bounded_async_metadata_checker_respects_offline_and_cancel() {
    let calls = Arc::new(AtomicUsize::new(0));
    let in_flight = Arc::new(AtomicUsize::new(0));
    let max_in_flight = Arc::new(AtomicUsize::new(0));
    let prober = Arc::new(CountingProber {
        calls: Arc::clone(&calls),
        in_flight: Arc::clone(&in_flight),
        max_in_flight: Arc::clone(&max_in_flight),
    });

    let mut rules = RuleSet::default();
    rules
        .add_deny_filter(DenyFilterRule {
            id: "deny-thumb".into(),
            name: "Thumbnails".into(),
            enabled: true,
            conditions: RuleConditions {
                filename: Some(TextCondition::new(TextOp::Wildcard, "*thumb*")),
                ..RuleConditions::default()
            },
        })
        .unwrap();
    let engine = Arc::new(RuleEngine::compile(&rules).unwrap());
    let checker = MetadataChecker::new(2);

    let links: Vec<CollectedLink> = (0..8)
        .map(|i| {
            let url = if i == 3 {
                "https://files.example.test/thumb_3.jpg".to_owned()
            } else {
                format!("https://files.example.test/item_{i}.mkv")
            };
            CollectedLink::from_url(&Url::parse(&url).unwrap(), LinkOrigin::Clipboard).unwrap()
        })
        .collect();

    let offline_results = checker
        .check_batch(
            links.clone(),
            Arc::clone(&prober) as Arc<dyn MetadataProber>,
            Arc::clone(&engine),
            true,
            CancelToken::default(),
        )
        .await
        .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(offline_results.len(), 8);

    let online_results = checker
        .check_batch(
            links.clone(),
            Arc::clone(&prober) as Arc<dyn MetadataProber>,
            Arc::clone(&engine),
            false,
            CancelToken::default(),
        )
        .await
        .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 8);
    assert!(max_in_flight.load(Ordering::SeqCst) <= 2);
    assert!(matches!(
        online_results[3].filter_decision,
        FilterDecision::Filtered { .. }
    ));
    assert_eq!(online_results[0].link.size, SizeInfo::Estimated(10_485_760));

    let cancel = CancelToken::default();
    cancel.cancel();
    let cancelled = checker
        .check_batch(
            links,
            prober as Arc<dyn MetadataProber>,
            engine,
            false,
            cancel,
        )
        .await
        .unwrap();
    assert_eq!(cancelled.len(), 0);
}

#[tokio::test]
async fn end_to_end_persistence_restore_duplicates_variants_restart_and_promotion() {
    let dir = tempdir().unwrap();
    let grabber_path = dir.path().join("grabber.db");
    let catalog = Catalog::open(&dir.path().join("catalog.db")).await.unwrap();
    let packages = Packages::open(&dir.path().join("packages.db"))
        .await
        .unwrap();
    let downloads_dir = dir.path().join("downloads");
    std::fs::create_dir_all(&downloads_dir).unwrap();

    let store = GrabberStore::open(&grabber_path).await.unwrap();
    assert_eq!(
        store.schema_version().await.unwrap(),
        CURRENT_SCHEMA_VERSION
    );
    store
        .save_rules(&sample_workflow_rules().unwrap())
        .await
        .unwrap();

    let batch = sample_workflow_links().unwrap();
    let first_template = batch[0].clone();
    let scope = DuplicateScope::from_catalog(&catalog).await.unwrap();
    let report = store
        .ingest_batch(batch, Pass::ByFile, &scope, false)
        .await
        .unwrap();
    assert_eq!(report.added_ids.len(), 3);
    assert_eq!(report.filtered_ids.len(), 1);
    assert_eq!(report.suppressed_duplicates, 1);

    let add_again = store
        .ingest_batch(vec![first_template], Pass::ByFile, &scope, true)
        .await
        .unwrap();
    assert_eq!(add_again.added_ids.len(), 1);

    let filtered = store.list_filtered().await.unwrap();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].rule_id, "deny-small");
    assert_eq!(
        store
            .restore_filtered(&[filtered[0].id])
            .await
            .unwrap()
            .added_ids
            .len(),
        1
    );
    assert_eq!(store.list_filtered().await.unwrap().len(), 0);

    let first_id = report.added_ids[0];
    store
        .bulk_edit(
            &[first_id],
            &BulkEdit {
                package_name: Some("EditedPkg".into()),
                comment: Some("manual edit".into()),
                media_preset: Some(MediaPreset::Max1080p),
                ..BulkEdit::default()
            },
        )
        .await
        .unwrap();
    drop(store);

    let reopened = GrabberStore::open(&grabber_path).await.unwrap();
    let links = reopened.list_links().await.unwrap();
    assert_eq!(links.len(), 5);
    let edited = links.iter().find(|l| l.id == first_id).unwrap();
    assert_eq!(edited.package_name, "EditedPkg");
    assert!(edited.link.overrides.contains(OverrideField::PackageName));
    assert_eq!(edited.link.auto_confirm, AutoConfirmMode::ConfirmOnly);

    let mut countdown = AutoConfirmCountdown::default();
    let ac_prefs = CollectionPrefs {
        auto_confirm_enabled: true,
        auto_confirm_delay_secs: 2,
        ..CollectionPrefs::default()
    };
    let pairs: Vec<(u64, &CollectedLink)> = links.iter().map(|s| (s.id, &s.link)).collect();
    countdown.arm(&ac_prefs, &pairs);
    assert!(matches!(
        countdown.state(),
        AutoConfirmState::Counting {
            remaining_secs: 2,
            ..
        }
    ));
    assert!(countdown.tick().is_none());
    assert!(countdown.tick().unwrap().contains(&first_id));

    let promo = reopened
        .promote_selected(&[first_id], &catalog, &packages, &downloads_dir)
        .await
        .unwrap();
    assert_eq!(promo.promoted_jobs.len(), 1);
    assert_eq!(catalog.list().await.unwrap().len(), 1);
    assert_eq!(reopened.list_links().await.unwrap().len(), 4);
}

#[tokio::test]
async fn backup_rollback_and_corrupt_store_recovery() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("grabber.db");
    let backup = dir.path().join("grabber.bak");
    let store = GrabberStore::open(&db_path).await.unwrap();
    store
        .ingest_batch(
            sample_workflow_links().unwrap(),
            Pass::ByUrl,
            &DuplicateScope::default(),
            false,
        )
        .await
        .unwrap();
    store.backup_to(&backup).await.unwrap();
    let before = store.list_links().await.unwrap().len();
    assert_eq!(before, 4);

    let corrupt_path = dir.path().join("corrupt.db");
    std::fs::write(&corrupt_path, b"not a valid sqlite database").unwrap();
    let (recovered, was_corrupt) = GrabberStore::open_or_recover(&corrupt_path).await.unwrap();
    assert!(was_corrupt);
    assert_eq!(
        recovered.schema_version().await.unwrap(),
        CURRENT_SCHEMA_VERSION
    );

    let restored = GrabberStore::restore_from_backup(&dir.path().join("restored.db"), &backup)
        .await
        .unwrap();
    assert_eq!(restored.list_links().await.unwrap().len(), before);
}

#[tokio::test]
async fn scale_and_baseline_measurements() {
    let dir = tempdir().unwrap();
    let store = GrabberStore::open(&dir.path().join("scale.db"))
        .await
        .unwrap();
    let rules = build_fifty_rules().unwrap();
    store.save_rules(&rules).await.unwrap();

    let pasted_100: String = (0..100)
        .map(|i| format!("https://files.example.test/batch_{}/file_{i}.zip", i % 40))
        .collect::<Vec<_>>()
        .join("\n");
    let t0 = Instant::now();
    let extracted_100 = extract_links_from_mixed(&pasted_100, None, LinkOrigin::ManualPaste);
    let rep_100 = store
        .ingest_batch(
            extracted_100,
            Pass::ByUrl,
            &DuplicateScope::default(),
            false,
        )
        .await
        .unwrap();
    let d_100 = t0.elapsed();
    assert_eq!(rep_100.added_ids.len(), 100);

    let imported_1000: Vec<CollectedLink> = (0..1000)
        .map(|i| {
            let url = format!("https://import.example.test/batch_{}/item_{i}.mkv", i % 40);
            CollectedLink::from_url(&Url::parse(&url).unwrap(), LinkOrigin::Import).unwrap()
        })
        .collect();
    let t1 = Instant::now();
    let rep_1000 = store
        .ingest_batch(
            imported_1000,
            Pass::ByUrl,
            &DuplicateScope::default(),
            false,
        )
        .await
        .unwrap();
    let d_1000 = t1.elapsed();
    assert_eq!(rep_1000.added_ids.len(), 1000);

    let engine = RuleEngine::compile(&rules).unwrap();
    let display_10000: Vec<CollectedLink> = (0..10_000)
        .map(|i| {
            let url = format!(
                "https://display.example.test/batch_{}/entry_{i}.bin",
                i % 40
            );
            CollectedLink::from_url(&Url::parse(&url).unwrap(), LinkOrigin::Import).unwrap()
        })
        .collect();
    let t2 = Instant::now();
    let dry = engine.dry_run(&display_10000, Pass::ByUrl);
    let d_10000 = t2.elapsed();
    assert_eq!(dry.len(), 10_000);

    let mut monitor = ClipboardMonitor::new();
    let mut source = SyntheticClipboard::new();
    let prefs = CollectionPrefs {
        clipboard_enabled: true,
        ..CollectionPrefs::default()
    };
    for _ in 0..50 {
        source.push_text("https://repeat.example.test/same.zip");
    }
    let t3 = Instant::now();
    let mut extracted_count = 0usize;
    let mut deduped_count = 0usize;
    for i in 0..50 {
        match monitor.poll(&mut source, &prefs, 1_000 + i * 100) {
            ClipboardPollOutcome::Extracted(_) => extracted_count += 1,
            ClipboardPollOutcome::UnchangedOrDuplicateEvent => deduped_count += 1,
            other => panic!("unexpected outcome: {other:?}"),
        }
    }
    let d_clip = t3.elapsed();
    assert_eq!(extracted_count, 1);
    assert_eq!(deduped_count, 49);

    let t4 = Instant::now();
    let reopened = GrabberStore::open(&dir.path().join("scale.db"))
        .await
        .unwrap();
    let persisted = reopened.list_links().await.unwrap();
    let d_restart = t4.elapsed();
    assert_eq!(persisted.len(), 1100);

    eprintln!(
        "DAILY_COLLECTION_BASELINES paste_100_ms={} import_1000_ms={} dryrun_10000x50rules_ms={} clip_50_repeat_us={} restart_1100_ms={}",
        d_100.as_millis(),
        d_1000.as_millis(),
        d_10000.as_millis(),
        d_clip.as_micros(),
        d_restart.as_millis()
    );
}
