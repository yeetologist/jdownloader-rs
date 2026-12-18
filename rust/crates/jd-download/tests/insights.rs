use jd_download::{
    catalog::{Job, State},
    checkpoint::JobId,
    insights::{
        Provider,
        disk::{ActiveReservation, ExtractionDemand, JobDemand, VolumeStatus, summarize_with},
        history::{
            FilePresence, HistoryFilter, HistoryRecord, HistoryStore, IntegrityStatus, RecordState,
            RetentionMode, RetentionPolicy,
        },
        identity::{Evidence, IdentityIndex, IdentityTier},
        profiles::{HostPolicy, ProfileStore, SpeedProfile},
        sanitize_url,
        troubleshoot::{
            ActionKind, DiagnosticEntry, EngineStatus, RawWaitScope, WaitEntry, build_summary,
            export_sanitized, load_waits,
        },
    },
    space,
};
use std::{fs, io, path::PathBuf, time::Instant};

#[test]
fn strong_identity_never_treats_filename_and_size_as_duplicate_proof() {
    let mut index = IdentityIndex::new();
    let sha_a = "a".repeat(64);
    let sha_b = "b".repeat(64);

    index.insert(Evidence {
        reference: String::from("h:1"),
        url: String::from("https://example.test/mirror1/movie.bin"),
        sha256: Some(sha_a.clone()),
        provider_id: None,
        filename: Some(String::from("movie.bin")),
        size_bytes: Some(1024),
    });
    index.insert(Evidence {
        reference: String::from("h:2"),
        url: String::from("https://pixeldrain.com/u/abc12345"),
        sha256: None,
        provider_id: None,
        filename: Some(String::from("clip.mp4")),
        size_bytes: Some(2048),
    });

    let same_name_only = index.lookup(&Evidence {
        reference: String::from("h:3"),
        url: String::from("https://other.test/different/movie.bin"),
        sha256: None,
        provider_id: None,
        filename: Some(String::from("movie.bin")),
        size_bytes: Some(1024),
    });
    assert_eq!(same_name_only.duplicates.len(), 0);
    assert_eq!(same_name_only.hints.len(), 1);

    let same_sha = index.lookup(&Evidence {
        reference: String::from("h:4"),
        url: String::from("https://other.test/different-name.bin"),
        sha256: Some(sha_a),
        provider_id: None,
        filename: Some(String::from("other.bin")),
        size_bytes: Some(1024),
    });
    assert_eq!(same_sha.duplicates.len(), 1);
    assert_eq!(same_sha.duplicates[0].tier, IdentityTier::TrustedSha256);

    let conflicting_sha = index.lookup(&Evidence {
        reference: String::from("h:5"),
        url: String::from("https://example.test/mirror1/movie.bin"),
        sha256: Some(sha_b),
        provider_id: None,
        filename: Some(String::from("movie.bin")),
        size_bytes: Some(1024),
    });
    assert_eq!(conflicting_sha.duplicates.len(), 0);
    assert_eq!(conflicting_sha.hints.len(), 1);

    let pixeldrain_api = index.lookup(&Evidence {
        reference: String::from("h:6"),
        url: String::from("https://pixeldrain.eu.cc/api/file/abc12345"),
        sha256: None,
        provider_id: None,
        filename: Some(String::from("renamed.mp4")),
        size_bytes: Some(2048),
    });
    assert_eq!(pixeldrain_api.duplicates.len(), 1);
    assert_eq!(pixeldrain_api.duplicates[0].tier, IdentityTier::ProviderId);
}

#[test]
fn speed_and_host_profiles_respect_hard_provider_caps_and_preserve_defaults()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let mut store = ProfileStore::load(dir.path())?;
    assert!(store.active.is_none());

    let default_bunkr = store.resolve_for_url("https://bunkr.sk/f/xyz", 3, 1, 1);
    assert_eq!(default_bunkr.effective_jobs, 3);
    assert_eq!(default_bunkr.effective_connections, 1);
    assert_eq!(default_bunkr.effective_speed_bps, None);

    store.upsert(SpeedProfile {
        name: String::from("FastNight"),
        global_speed_bps: Some(5_000_000),
        max_jobs: Some(60),
        max_per_host: Some(10),
        max_connections: Some(16),
        host_policies: vec![
            HostPolicy {
                host_pattern: String::from("pixeldrain"),
                enabled: true,
                speed_bps: Some(1_000_000),
                max_simultaneous: Some(12),
                max_connections: Some(8),
            },
            HostPolicy {
                host_pattern: String::from("*.gofile.io"),
                enabled: true,
                speed_bps: None,
                max_simultaneous: Some(6),
                max_connections: Some(8),
            },
        ],
    })?;
    store.activate("FastNight")?;
    store.save(dir.path())?;

    let reloaded = ProfileStore::load(dir.path())?;
    let pd = reloaded.resolve_for_url("https://pixeldrain.com/u/test123", 3, 1, 1);
    assert_eq!(pd.effective_jobs, 40);
    assert_eq!(pd.effective_per_host, 5);
    assert_eq!(pd.effective_connections, 1);
    assert_eq!(pd.effective_speed_bps, Some(1_000_000));
    assert!(pd.clamped_by_provider);

    let gf = reloaded.resolve_for_url("https://store1.gofile.io/download/123/a.zip", 3, 1, 1);
    assert_eq!(gf.effective_connections, 3);
    assert_eq!(gf.effective_per_host, 6);
    assert_eq!(gf.effective_speed_bps, Some(5_000_000));
    assert!(gf.clamped_by_provider);

    let bunkr = reloaded.resolve_for_url("https://bunkr.cr/f/demo", 3, 1, 1);
    assert_eq!(bunkr.effective_connections, 1);
    assert!(bunkr.clamped_by_provider);

    let filester = reloaded.resolve_for_url("https://filester.me/d/abcdef", 3, 1, 1);
    assert_eq!(filester.effective_connections, 4);
    assert!(filester.clamped_by_provider);

    Ok(())
}

#[test]
fn disk_overview_avoids_double_counting_and_tracks_unknowns() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let jobs = vec![
        JobDemand {
            job_id: JobId(1),
            output: dir.path().join("archive.zip"),
            total_bytes: Some(1000),
            staged_bytes: 400,
            staged_path: dir.path().join("1"),
            is_archive: true,
        },
        JobDemand {
            job_id: JobId(2),
            output: dir.path().join("stream.bin"),
            total_bytes: None,
            staged_bytes: 50,
            staged_path: dir.path().join("2"),
            is_archive: false,
        },
    ];
    let duplicate_extraction = vec![ExtractionDemand {
        archive_path: dir.path().join("archive.zip"),
        destination_dir: dir.path().to_path_buf(),
        estimated_bytes: 1000,
    }];
    let reservations = vec![
        ActiveReservation {
            path: dir.path().to_path_buf(),
            job_id: Some(JobId(1)),
            bytes: 600,
        },
        ActiveReservation {
            path: dir.path().to_path_buf(),
            job_id: None,
            bytes: 250,
        },
    ];

    let overview = summarize_with(
        &jobs,
        &duplicate_extraction,
        &reservations,
        true,
        |_| Ok(space::FORCED_FREE + 5000),
        |_| Ok(String::from("dev:1")),
    )?;
    assert_eq!(overview.volumes.len(), 1);
    let vol = &overview.volumes[0];
    assert_eq!(vol.known_download_remaining_bytes, 600);
    assert_eq!(vol.already_staged_bytes, 450);
    assert_eq!(vol.extraction_estimate_bytes, 1000);
    assert_eq!(vol.extraction_count, 1);
    assert_eq!(vol.active_reservation_bytes, 250);
    assert_eq!(vol.unknown_size_jobs, 1);
    assert_eq!(
        vol.total_required_bytes,
        600 + 1000 + 250 + space::FORCED_FREE
    );
    assert_eq!(vol.status, VolumeStatus::UnknownSize);
    Ok(())
}

#[test]
fn troubleshoot_reads_waits_and_redacts_tokens() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("waits.json"),
        r#"{"version":1,"entries":[{"scope":{"host":"bunkr.sk"},"cause":"host-unavailable","since_ms":1000,"until_ms":61000,"detail":"http-502?token=secret","retries":2}]}"#,
    )?;
    let waits = load_waits(dir.path())?;
    assert_eq!(waits.len(), 1);

    let jobs = vec![
        Job {
            id: JobId(10),
            url: String::from("https://user:pass@bunkr.sk/f/item?token=SUPERSECRET#frag"),
            output: PathBuf::from("/tmp/video.mp4"),
            digest: None,
            state: State::Queued,
        },
        Job {
            id: JobId(11),
            url: String::from("https://example.test/file.zip?auth=TOPSECRET"),
            output: PathBuf::from("/tmp/file.zip"),
            digest: None,
            state: State::Failed,
        },
    ];
    let diags = vec![DiagnosticEntry {
        job_id: 11,
        attempt: 1,
        timestamp_secs: 100,
        state: String::from("Failed"),
        category: String::from("storage"),
        detail: String::from("disk-full"),
        action: String::from("Check free space"),
    }];
    let summary = build_summary(&jobs, &diags, &waits, 11_000);
    assert_eq!(summary.host_cooldowns.len(), 1);
    assert_eq!(summary.host_cooldowns[0].remaining_secs, 50);
    assert_eq!(summary.items.len(), 2);

    let first = &summary.items[0];
    assert_eq!(first.engine_status, EngineStatus::Waiting);
    assert_eq!(first.cooldown_remaining_secs, Some(50));
    assert!(first.actions.contains(&ActionKind::ClearWait));
    assert!(!first.sanitized_source.contains("SUPERSECRET"));
    assert!(!first.sanitized_source.contains("pass"));

    let second = &summary.items[1];
    assert_eq!(second.engine_status, EngineStatus::Blocked);
    assert!(second.actions.contains(&ActionKind::CheckDisk));

    let report = export_sanitized(&summary);
    assert!(!report.contains("SUPERSECRET"));
    assert!(!report.contains("TOPSECRET"));
    assert!(!report.contains("pass"));
    assert_eq!(
        sanitize_url("https://u:p@example.test/a/b?token=1#x"),
        "https://example.test/a/b"
    );

    fs::write(
        dir.path().join("waits.json"),
        r#"{"version":99,"entries":[]}"#,
    )?;
    assert!(load_waits(dir.path()).is_err());
    let _ = WaitEntry {
        scope: RawWaitScope::Job(1),
        cause: String::from("retry"),
        since_ms: 0,
        until_ms: 10,
        detail: String::new(),
        retries: 0,
    };
    Ok(())
}

#[tokio::test]
async fn history_search_missing_retention_and_ten_thousand_scale()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let store = HistoryStore::open(dir.path()).await?;

    let existing_file = dir.path().join("present.bin");
    fs::write(&existing_file, b"hello-world")?;
    let missing_file = dir.path().join("gone.bin");
    let sha = "c".repeat(64);

    store
        .upsert_batch(&[
            HistoryRecord {
                id: 0,
                job_id: 1,
                state: RecordState::Completed,
                completed_at_ms: 1_700_000_100_000,
                provider: Provider::Pixeldrain,
                package: Some(String::from("AlbumA")),
                filename: String::from("present.bin"),
                destination: existing_file.clone(),
                sanitized_source: String::from("https://pixeldrain.com/u/dup123"),
                size_bytes: Some(11),
                integrity: IntegrityStatus::VerifiedSha256,
                digest: Some(sha.clone()),
                provider_id: Some(String::from("pixeldrain:dup123")),
            },
            HistoryRecord {
                id: 0,
                job_id: 2,
                state: RecordState::Completed,
                completed_at_ms: 1_700_000_200_000,
                provider: Provider::Direct,
                package: Some(String::from("AlbumB")),
                filename: String::from("gone.bin"),
                destination: missing_file,
                sanitized_source: String::from("https://example.test/gone.bin"),
                size_bytes: Some(11),
                integrity: IntegrityStatus::VerifiedSha256,
                digest: Some(sha),
                provider_id: None,
            },
        ])
        .await?;

    let res = store
        .query(
            &HistoryFilter {
                provider: Some(Provider::Pixeldrain),
                package: Some(String::from("AlbumA")),
                integrity: Some(IntegrityStatus::VerifiedSha256),
                ..HistoryFilter::default()
            },
            true,
        )
        .await?;
    assert_eq!(res.matched_count, 1);
    assert_eq!(res.items[0].presence, FilePresence::Present);
    assert_eq!(res.items[0].duplicates.len(), 1);

    let missing = store
        .query(
            &HistoryFilter {
                missing_only: true,
                ..HistoryFilter::default()
            },
            true,
        )
        .await?;
    assert_eq!(missing.matched_count, 1);
    assert_eq!(missing.items[0].record.job_id, 2);

    let policy = RetentionPolicy {
        version: 1,
        mode: RetentionMode::MaxEntries,
        max_entries: Some(1),
        max_age_days: None,
        completed_only: false,
    };
    policy.save(dir.path())?;
    let loaded_policy = RetentionPolicy::load(dir.path())?;
    assert_eq!(loaded_policy, policy);
    let pruned = store
        .apply_retention(&loaded_policy, 1_700_000_300_000)
        .await?;
    assert_eq!(pruned, 1);
    assert_eq!(store.list_all().await?.len(), 1);

    Ok(())
}

#[tokio::test]
async fn history_ten_thousand_scale() -> Result<(), Box<dyn std::error::Error>> {
    let scale_dir = tempfile::tempdir()?;
    let scale_store = HistoryStore::open(scale_dir.path()).await?;
    let mut batch = Vec::with_capacity(10_000);
    for i in 1..=10_000u64 {
        let provider = match i % 5 {
            0 => Provider::GoFile,
            1 => Provider::Bunkr,
            2 => Provider::Pixeldrain,
            3 => Provider::Filester,
            _ => Provider::Direct,
        };
        batch.push(HistoryRecord {
            id: 0,
            job_id: i,
            state: RecordState::Completed,
            completed_at_ms: 1_700_000_000_000 + i,
            provider,
            package: Some(format!("pkg-{}", i % 20)),
            filename: format!("file-{i}.bin"),
            destination: scale_dir.path().join(format!("file-{i}.bin")),
            sanitized_source: format!("https://example.test/files/{i}.bin"),
            size_bytes: Some(1024 + (i % 4096)),
            integrity: IntegrityStatus::Unverified,
            digest: None,
            provider_id: None,
        });
    }
    let t0 = Instant::now();
    scale_store.upsert_batch(&batch).await?;
    let insert_ms = t0.elapsed().as_millis();

    let t1 = Instant::now();
    let page = scale_store
        .query(
            &HistoryFilter {
                provider: Some(Provider::Pixeldrain),
                offset: 0,
                limit: Some(50),
                ..HistoryFilter::default()
            },
            false,
        )
        .await?;
    let query_ms = t1.elapsed().as_millis();
    assert_eq!(page.total_records, 10_000);
    assert_eq!(page.matched_count, 2_000);
    assert_eq!(page.items.len(), 50);
    eprintln!("history_10k insert_ms={insert_ms} query_ms={query_ms}");

    Ok(())
}
