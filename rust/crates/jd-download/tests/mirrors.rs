use jd_download::{
    checkpoint::JobId,
    mirrors::{
        Availability, CandidateState, EquivalenceReason, Error, FailureKind, GroupId,
        GroupingOrigin, HashKind, JavaDecision, JavaMirrorBucket, JavaMirrorSettings, MirrorHash,
        MirrorStore, Registration, Relationship, SourceIdentity, canonicalize_url,
        classify_relationship, java_is_mirror_candidate, verify_published_output,
    },
};
use sha2::{Digest as _, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
};

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn source(
    url: &str,
    filename: &str,
    verified_size: Option<u64>,
    unverified_size: Option<u64>,
    hash: Option<MirrorHash>,
    provider_mirror_id: Option<&str>,
) -> SourceIdentity {
    SourceIdentity {
        url: url.to_owned(),
        package: Some("pkg".to_owned()),
        filename: filename.to_owned(),
        verified_size,
        unverified_size,
        hash,
        provider_mirror_id: provider_mirror_id.map(ToOwned::to_owned),
        provider_flagged: false,
    }
}

fn load_java_fixture() -> Result<HashMap<String, String>, String> {
    let fixture = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/mirrors-java.txt"),
    )
    .map_err(|e| e.to_string())?;
    let mut expected = HashMap::new();
    for line in fixture.lines().filter(|l| !l.trim().is_empty()) {
        let (k, v) = line
            .split_once(' ')
            .ok_or_else(|| "bad fixture line".to_owned())?;
        expected.insert(k.to_owned(), v.to_owned());
    }
    Ok(expected)
}

#[test]
fn matches_recorded_java_mirror_package_fixture() {
    let expected = load_java_fixture().unwrap();
    assert_eq!(expected.len(), 49);
    let sha_a = MirrorHash::new(HashKind::Sha256, &"a".repeat(64)).unwrap();
    let sha_b = MirrorHash::new(HashKind::Sha256, &"b".repeat(64)).unwrap();

    let mut bucket = JavaMirrorBucket::new("/tmp/file.bin".to_owned());
    assert_eq!(bucket.try_add(Some(1024), Some(&sha_a)), None);
    assert_eq!(expected["mirror_package_add_first"], "null");
    assert_eq!(bucket.try_add(Some(1024), Some(&sha_a)), None);
    assert_eq!(expected["mirror_package_add_same"], "null");
    let split_size = bucket.try_add(Some(2048), Some(&sha_a));
    assert!(split_size.as_deref().is_some_and(|s| s.ends_with("/2048")));
    assert_eq!(expected["mirror_package_split_size"], "true");
    let split_hash = bucket.try_add(Some(1024), Some(&sha_b));
    assert!(
        split_hash
            .as_deref()
            .is_some_and(|s| s.ends_with(&format!("/{}", sha_b.hex)))
    );
    assert_eq!(expected["mirror_package_split_hash"], "true");

    let items = [
        (Some(1024), Some(&sha_a)),
        (Some(1024), Some(&sha_a)),
        (Some(2048), Some(&sha_a)),
        (Some(1024), Some(&sha_b)),
    ];
    let mut buckets: HashMap<String, JavaMirrorBucket> = HashMap::new();
    for (sz, hs) in items {
        let mut id = "/tmp/file.bin".to_owned();
        let mut seen = HashSet::new();
        seen.insert(id.clone());
        loop {
            let entry = buckets
                .entry(id.clone())
                .or_insert_with(|| JavaMirrorBucket::new(id.clone()));
            match entry.try_add(sz, hs) {
                Some(next) if seen.insert(next.clone()) => id = next,
                None | Some(_) => break,
            }
        }
    }
    let total_bytes: u64 = buckets.values().filter_map(|b| b.bytes_total).sum();
    assert_eq!(buckets.len(), 3);
    assert_eq!(total_bytes, 4096);
    assert!(expected["aggregator_mirror_groups"].starts_with("total=3,bytes=4096,"));
}

#[test]
fn matches_recorded_java_watchdog_decisions() {
    let expected = load_java_fixture().unwrap();
    assert_eq!(expected.len(), 49);
    let sha_a = MirrorHash::new(HashKind::Sha256, &"a".repeat(64)).unwrap();
    let sha_b = MirrorHash::new(HashKind::Sha256, &"b".repeat(64)).unwrap();
    let md5_a = MirrorHash::new(HashKind::Md5, "0123456789abcdef0123456789abcdef").unwrap();

    let l1 = source(
        "http://a.local/1",
        "file.bin",
        Some(1024),
        None,
        Some(sha_a.clone()),
        None,
    );
    let l_diff_hash = source(
        "http://b.local/1",
        "file.bin",
        Some(1024),
        None,
        Some(sha_b),
        None,
    );
    let same_a = source("http://a.local/2", "same.bin", Some(1000), None, None, None);
    let same_b = source("http://b.local/2", "same.bin", Some(1000), None, None, None);
    let unverified = source("http://c.local/2", "same.bin", None, Some(1000), None, None);
    let diff_case = source("http://d.local/2", "SAME.BIN", Some(1000), None, None, None);
    let unknown_size = source("http://e.local/2", "same.bin", None, None, None, None);
    let diff_size = source("http://f.local/2", "same.bin", Some(2000), None, None, None);
    let diff_name_same_hash = source(
        "http://g.local/2",
        "other.bin",
        Some(1024),
        None,
        Some(sha_a),
        None,
    );
    let diff_name_md5 = source(
        "http://h.local/2",
        "other.bin",
        Some(1024),
        None,
        Some(md5_a),
        None,
    );

    let decisions = [
        ("SAFE", JavaDecision::Safe),
        ("AUTO", JavaDecision::Auto),
        ("FILENAME_FILESIZE", JavaDecision::FilenameFilesize),
        ("FILENAME", JavaDecision::Filename),
        ("DISABLED", JavaDecision::Disabled),
    ];
    for (label, decision) in decisions {
        let cfg = JavaMirrorSettings {
            decision,
            ..JavaMirrorSettings::default()
        };
        let cases = [
            ("wd_same_name_size_nohash_", &same_a, &same_b),
            ("wd_same_name_unverifiedsize_", &same_a, &unverified),
            ("wd_same_name_diffcase_", &same_a, &diff_case),
            ("wd_same_name_unknownsize_", &same_a, &unknown_size),
            ("wd_same_name_diffsize_", &same_a, &diff_size),
            ("wd_same_name_diffhash_", &l1, &l_diff_hash),
            ("wd_diff_name_samehash_", &l1, &diff_name_same_hash),
            ("wd_diff_name_diffhashtype_", &l1, &diff_name_md5),
        ];
        for (prefix, left, right) in cases {
            let key = format!("{prefix}{label}");
            let got = java_is_mirror_candidate(left, right, cfg).to_string();
            assert_eq!(got, expected[&key], "mismatch for {key}");
        }
    }
}

#[test]
fn native_identification_rejects_filename_only_and_same_name_size_without_digest() {
    let same_a = source(
        "http://m1.local/archive.bin",
        "archive.bin",
        Some(1024),
        None,
        None,
        None,
    );
    let same_b = source(
        "http://m2.local/archive.bin",
        "archive.bin",
        Some(1024),
        None,
        None,
        None,
    );
    assert_eq!(
        classify_relationship(&same_a, &same_b).unwrap(),
        (Relationship::Distinct, None)
    );

    let alias_a = source(
        "http://M1.LOCAL:80/archive.bin",
        "archive.bin",
        Some(1024),
        None,
        None,
        None,
    );
    let alias_b = source(
        "http://m1.local./archive.bin",
        "archive.bin",
        Some(1024),
        None,
        None,
        None,
    );
    assert_eq!(
        canonicalize_url(&alias_a.url).unwrap().0,
        canonicalize_url(&alias_b.url).unwrap().0
    );
    assert_eq!(
        classify_relationship(&alias_a, &alias_b).unwrap(),
        (Relationship::UrlAlias, None)
    );

    let sha = MirrorHash::new(HashKind::Sha256, &sha256_hex(b"verified content")).unwrap();
    let verified_a = source(
        "http://m1.local/a.bin",
        "a.bin",
        Some(16),
        None,
        Some(sha.clone()),
        None,
    );
    let verified_b = source(
        "http://m2.local/b.bin",
        "b.bin",
        Some(16),
        None,
        Some(sha),
        None,
    );
    assert_eq!(
        classify_relationship(&verified_a, &verified_b).unwrap(),
        (
            Relationship::Mirror,
            Some(EquivalenceReason::VerifiedDigest)
        )
    );

    let pid_a = source(
        "http://m1.local/x",
        "x.bin",
        None,
        None,
        None,
        Some("prov-77"),
    );
    let pid_b = source(
        "http://m2.local/y",
        "y.bin",
        None,
        None,
        None,
        Some("prov-77"),
    );
    assert_eq!(
        classify_relationship(&pid_a, &pid_b).unwrap(),
        (
            Relationship::Mirror,
            Some(EquivalenceReason::ProviderMirrorId)
        )
    );

    let mut flagged = verified_a;
    flagged.provider_flagged = true;
    assert!(matches!(
        classify_relationship(&flagged, &verified_b),
        Err(Error::ProviderFlagged)
    ));
}

#[tokio::test]
async fn store_rejects_url_aliases_and_unverified_same_name_size() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("mirrors.db");
    let out = dir.path().join("payload.bin");
    let sha = MirrorHash::new(HashKind::Sha256, &sha256_hex(b"mirror-payload")).unwrap();

    let store = MirrorStore::open(&db).await.unwrap();
    store
        .register(
            &Registration {
                job: None,
                target_output: out.clone(),
                source: source(
                    "http://m1.local/p.bin",
                    "payload.bin",
                    Some(14),
                    None,
                    Some(sha.clone()),
                    None,
                ),
                user_priority: 1,
                manual_group: None,
            },
            100,
        )
        .await
        .unwrap();
    let alias_err = store
        .register(
            &Registration {
                job: None,
                target_output: out,
                source: source(
                    "http://M1.LOCAL:80/p.bin",
                    "payload.bin",
                    Some(14),
                    None,
                    Some(sha),
                    None,
                ),
                user_priority: 10,
                manual_group: None,
            },
            102,
        )
        .await;
    assert!(matches!(alias_err, Err(Error::UrlAliasDuplicate)));

    let unverified_out = dir.path().join("same_name_size.bin");
    store
        .register(
            &Registration {
                job: None,
                target_output: unverified_out.clone(),
                source: source(
                    "http://u1.local/f.bin",
                    "f.bin",
                    Some(500),
                    None,
                    None,
                    None,
                ),
                user_priority: 0,
                manual_group: None,
            },
            103,
        )
        .await
        .unwrap();
    let insufficient = store
        .register(
            &Registration {
                job: None,
                target_output: unverified_out,
                source: source(
                    "http://u2.local/f.bin",
                    "f.bin",
                    Some(500),
                    None,
                    None,
                    None,
                ),
                user_priority: 0,
                manual_group: None,
            },
            104,
        )
        .await;
    assert!(matches!(insufficient, Err(Error::InsufficientIdentity)));
}

#[tokio::test]
async fn store_persists_membership_prevents_duplicate_dispatch_and_handles_fallback() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("mirrors.db");
    let out = dir.path().join("payload.bin");
    let sha = MirrorHash::new(HashKind::Sha256, &sha256_hex(b"mirror-payload")).unwrap();

    let store = MirrorStore::open(&db).await.unwrap();
    let (g1, j1) = store
        .register(
            &Registration {
                job: None,
                target_output: out.clone(),
                source: source(
                    "http://m1.local/p.bin",
                    "payload.bin",
                    Some(14),
                    None,
                    Some(sha.clone()),
                    None,
                ),
                user_priority: 1,
                manual_group: None,
            },
            100,
        )
        .await
        .unwrap();
    let (g2, j2) = store
        .register(
            &Registration {
                job: None,
                target_output: out,
                source: source(
                    "http://m2.local/p.bin",
                    "payload.bin",
                    Some(14),
                    None,
                    Some(sha),
                    None,
                ),
                user_priority: 5,
                manual_group: None,
            },
            101,
        )
        .await
        .unwrap();
    assert_eq!(g1, g2);

    drop(store);
    let store = MirrorStore::open(&db).await.unwrap();
    let claimed = store.claim_next_for_group(g1, 110).await.unwrap().unwrap();
    assert_eq!(claimed.job, j2);
    assert!(store.claim_next_for_group(g1, 111).await.unwrap().is_none());

    let group = store.group(g1).await.unwrap().unwrap();
    let m1 = group.members.iter().find(|m| m.job == j1).unwrap();
    assert_eq!(m1.state, CandidateState::MirrorLoading { active_job: j2 });

    let can_fallback = store
        .fail_active(
            j2,
            &FailureKind::Transient {
                cooldown_secs: 60,
                reason: "http 429".to_owned(),
            },
            120,
        )
        .await
        .unwrap();
    assert!(can_fallback);

    let fallback = store.claim_next_for_group(g1, 121).await.unwrap().unwrap();
    assert_eq!(fallback.job, j1);
    let siblings = store.complete_active(j1, 130).await.unwrap();
    assert_eq!(siblings, vec![j2]);

    let final_group = store.group(g1).await.unwrap().unwrap();
    assert_eq!(final_group.winner, Some(j1));
    assert_eq!(final_group.aggregate().availability, Availability::Online);
    assert!(final_group.aggregate().finished);
    let m2 = final_group.members.iter().find(|m| m.job == j2).unwrap();
    assert_eq!(m2.state, CandidateState::FinishedMirror { winner: j1 });
    assert!(store.claim_next_for_group(g1, 200).await.unwrap().is_none());

    let history = store.history(Some(g1)).await.unwrap();
    let events: Vec<&str> = history.iter().map(|h| h.event.as_str()).collect();
    assert!(events.contains(&"dispatched"));
    assert!(events.contains(&"cooldown"));
    assert!(events.contains(&"completed"));
    assert!(events.contains(&"finished_mirror"));
}

#[tokio::test]
async fn manual_grouping_user_overrides_and_conservative_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("mirrors.db");
    let store = MirrorStore::open(&db).await.unwrap();

    let (g1, j1) = store
        .register(
            &Registration {
                job: Some(JobId(10)),
                target_output: dir.path().join("manual.bin"),
                source: source("http://a.local/m.bin", "m.bin", Some(100), None, None, None),
                user_priority: 0,
                manual_group: None,
            },
            10,
        )
        .await
        .unwrap();
    let (g2, j2) = store
        .register(
            &Registration {
                job: Some(JobId(11)),
                target_output: dir.path().join("manual.bin"),
                source: source("http://b.local/m.bin", "m.bin", Some(100), None, None, None),
                user_priority: 0,
                manual_group: Some(g1),
            },
            11,
        )
        .await
        .unwrap();
    assert_eq!(g1, g2);

    let conflict_size = store
        .register(
            &Registration {
                job: Some(JobId(12)),
                target_output: dir.path().join("manual.bin"),
                source: source("http://c.local/m.bin", "m.bin", Some(200), None, None, None),
                user_priority: 0,
                manual_group: Some(g1),
            },
            12,
        )
        .await;
    assert!(matches!(conflict_size, Err(Error::ConflictingSize)));

    store.set_preferred(g1, j2, 13).await.unwrap();
    let chosen = store.claim_next_for_group(g1, 14).await.unwrap().unwrap();
    assert_eq!(chosen.job, j2);

    let can_fallback = store
        .fail_active(j2, &FailureKind::UserCancelled, 15)
        .await
        .unwrap();
    assert!(!can_fallback);
    assert!(store.claim_next_for_group(g1, 16).await.unwrap().is_none());

    let group = store.group(g1).await.unwrap().unwrap();
    assert_eq!(group.origin, GroupingOrigin::Automatic);
    assert_eq!(
        group.members.iter().find(|m| m.job == j1).unwrap().state,
        CandidateState::Cancelled
    );
    assert_eq!(
        group.members.iter().find(|m| m.job == j2).unwrap().state,
        CandidateState::Cancelled
    );

    let new_gid = store
        .ungroup(j1, &dir.path().join("split.bin"), 17)
        .await
        .unwrap();
    assert_ne!(new_gid, GroupId(0));
    assert_ne!(new_gid, g1);
}

#[tokio::test]
async fn crash_recovery_never_adopts_unrelated_output_and_adopts_verified_output() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("mirrors.db");
    let out = dir.path().join("verified.bin");
    let payload = b"exact verified mirror bytes";
    let sha = MirrorHash::new(HashKind::Sha256, &sha256_hex(payload)).unwrap();

    let store = MirrorStore::open(&db).await.unwrap();
    let (g1, j1) = store
        .register(
            &Registration {
                job: None,
                target_output: out.clone(),
                source: source(
                    "http://m1.local/v.bin",
                    "v.bin",
                    Some(payload.len() as u64),
                    None,
                    Some(sha.clone()),
                    None,
                ),
                user_priority: 0,
                manual_group: None,
            },
            1,
        )
        .await
        .unwrap();
    let (_, j2) = store
        .register(
            &Registration {
                job: None,
                target_output: out.clone(),
                source: source(
                    "http://m2.local/v.bin",
                    "v.bin",
                    Some(payload.len() as u64),
                    None,
                    Some(sha),
                    None,
                ),
                user_priority: 0,
                manual_group: None,
            },
            2,
        )
        .await
        .unwrap();

    let active = store.claim_next_for_group(g1, 3).await.unwrap().unwrap();
    assert_eq!(active.job, j1);

    let unrelated = b"WRONG bytes of same length!";
    assert_eq!(unrelated.len(), payload.len());
    fs::write(&out, unrelated).unwrap();

    let report = store
        .recover_after_restart(4, verify_published_output)
        .await
        .unwrap();
    assert_eq!(report.completed_groups, Vec::new());
    assert_eq!(report.requeued_jobs, vec![(g1, j1)]);
    let g = store.group(g1).await.unwrap().unwrap();
    assert_eq!(g.winner, None);
    assert!(g.members.iter().all(|m| m.state == CandidateState::Queued));

    let active2 = store.claim_next_for_group(g1, 5).await.unwrap().unwrap();
    assert_eq!(active2.job, j2);
    fs::write(&out, payload).unwrap();

    let report2 = store
        .recover_after_restart(6, verify_published_output)
        .await
        .unwrap();
    assert_eq!(report2.completed_groups, vec![(g1, j2)]);
    assert_eq!(report2.requeued_jobs, Vec::new());
    let g = store.group(g1).await.unwrap().unwrap();
    assert_eq!(g.winner, Some(j2));
    assert_eq!(
        g.members.iter().find(|m| m.job == j2).unwrap().state,
        CandidateState::Completed
    );
    assert_eq!(
        g.members.iter().find(|m| m.job == j1).unwrap().state,
        CandidateState::FinishedMirror { winner: j2 }
    );
}
