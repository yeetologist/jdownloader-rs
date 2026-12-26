use jd_download::{
    destination::{Error, Reservation, Root},
    publish::{Collision, NameError, validate_name},
};
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Write},
    sync::Barrier,
    thread,
};
use tempfile::tempdir;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn approval_requires_an_existing_absolute_directory() -> TestResult {
    let dir = tempdir()?;
    for relative in ["", ".", "downloads"] {
        assert!(matches!(
            Root::approve_trusted(relative),
            Err(Error::RelativeRoot)
        ));
    }
    let missing = dir.path().join("missing");
    assert!(
        matches!(Root::approve_trusted(&missing), Err(Error::Inspect { source, .. }) if source.kind() == io::ErrorKind::NotFound)
    );
    assert!(!missing.try_exists()?);
    fs::write(&missing, b"keep")?;
    assert!(matches!(
        Root::approve_trusted(&missing),
        Err(Error::NotDirectory(_))
    ));
    assert_eq!(fs::read(missing)?, b"keep");
    let root = Root::approve_trusted(dir.path().join("."))?;
    assert_eq!(root.path(), dir.path().canonicalize()?);
    Ok(())
}

#[test]
fn invalid_leaves_and_overlong_suffixes_never_reserve() -> TestResult {
    let dir = tempdir()?;
    let root = Root::approve_trusted(dir.path())?;
    let numbered = Collision::Numbered {
        max_suffix: u16::MAX,
    };
    for name in [
        "",
        "..",
        "../escape",
        "a\\b",
        "file:stream",
        "CON",
        "a.",
        "\u{202e}bin",
    ] {
        assert!(
            matches!(root.reserve(name, numbered), Err(Error::InvalidName(e)) if Err(e) == validate_name(name))
        );
    }
    let long = "文".repeat(84);
    let held = root.reserve(&long, numbered)?;
    assert!(matches!(
        root.reserve(&long, numbered),
        Err(Error::InvalidName(NameError::TooLong))
    ));
    drop(held);
    assert_eq!(root.reserve(&long, numbered)?.name(), long);
    assert_eq!(fs::read_dir(root.path())?.count(), 0);
    Ok(())
}

#[test]
fn suffixes_use_first_gap_within_an_inclusive_budget() -> TestResult {
    let dir = tempdir()?;
    let root = Root::approve_trusted(dir.path())?;
    for (name, pattern) in [
        (".env", ".env #"),
        ("文.tar.gz", "文.tar #.gz"),
        ("x..a", "x. #.a"),
        ("plain", "plain #"),
    ] {
        let leaf = |i| pattern.replace('#', &format!("({i})"));
        fs::write(root.path().join(name), b"old")?;
        fs::create_dir(root.path().join(leaf(1)))?;
        let mut held = Vec::new();
        for i in 2..=32 {
            assert!(
                matches!(root.reserve(name, Collision::Numbered { max_suffix: i - 1 }), Err(Error::Occupied { attempts, path }) if attempts == u32::from(i) && path == root.path().join(leaf(i-1)))
            );
            let slot = root.reserve(name, Collision::Numbered { max_suffix: i })?;
            assert_eq!(slot.name(), leaf(i));
            assert_eq!(slot.path(), root.path().join(leaf(i)));
            held.push(slot);
        }
        drop(held.remove(8));
        let reused = root.reserve(name, Collision::Numbered { max_suffix: 32 })?;
        assert_eq!(reused.name(), leaf(10));
        assert!(matches!(
            root.reserve(&leaf(10), Collision::Fail),
            Err(Error::Occupied { attempts: 1, .. })
        ));
        assert_eq!(fs::read(root.path().join(name))?, b"old");
    }
    Ok(())
}

#[test]
fn independent_handles_race_for_the_same_slots_without_placeholders() -> TestResult {
    let dir = tempdir()?;
    let other = tempdir()?;
    let separate = Root::approve_trusted(other.path())?;
    let _unrelated = separate.reserve("race", Collision::Fail)?;
    let gate = Barrier::new(16);
    for (policy, capacity) in [
        (Collision::Fail, 1),
        (Collision::Numbered { max_suffix: 6 }, 7),
    ] {
        let roots = (0..16)
            .map(|_| Root::approve_trusted(dir.path()))
            .collect::<Result<Vec<_>, _>>()?;
        let held = thread::scope(|scope| {
            let workers = roots
                .iter()
                .map(|root| {
                    scope.spawn(|| {
                        gate.wait();
                        root.reserve("race", policy)
                    })
                })
                .collect::<Vec<_>>();
            workers
                .into_iter()
                .filter_map(|worker| match worker.join().expect("worker failed") {
                    Ok(slot) => Some(slot),
                    Err(Error::Occupied { attempts, .. }) => {
                        assert_eq!(attempts, capacity);
                        None
                    }
                    Err(e) => panic!("unexpected reservation failure: {e}"),
                })
                .collect::<Vec<_>>()
        });
        let names = held.iter().map(Reservation::name).collect::<BTreeSet<_>>();
        assert!(names.contains("race"));
        assert_eq!(held.len(), capacity as usize);
        assert_eq!(names.len(), held.len());
        assert_eq!(fs::read_dir(dir.path())?.count(), 0);
        drop(held);
        assert_eq!(roots[0].reserve("race", Collision::Fail)?.name(), "race");
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn canonical_aliases_share_claims_and_leaf_links_are_never_followed() -> TestResult {
    use std::os::unix::fs::symlink;
    let dir = tempdir()?;
    let parent = dir.path();
    fs::create_dir(parent.join("approved"))?;
    symlink("approved", parent.join("alias"))?;
    let root = Root::approve_trusted(parent.join("approved"))?;
    let alias = Root::approve_trusted(parent.join("alias"))?;
    let held = root.reserve("x", Collision::Fail)?;
    assert!(matches!(
        alias.reserve("x", Collision::Fail),
        Err(Error::Occupied { .. })
    ));
    fs::write(parent.join("outside"), b"old")?;
    for (leaf, target) in [
        ("x (1)", "../outside"),
        ("x (2)", "missing"),
        ("x (3)", "x (3)"),
    ] {
        symlink(target, root.path().join(leaf))?;
    }
    let slot = alias.reserve("x", Collision::Numbered { max_suffix: 4 })?;
    assert_eq!(slot.name(), "x (4)");
    drop((held, slot));
    assert_eq!(
        fs::read_link(root.path().join("x (2)"))?,
        std::path::Path::new("missing")
    );
    assert_eq!(fs::read(parent.join("outside"))?, b"old");
    Ok(())
}

#[test]
fn lost_root_is_not_a_free_slot() -> TestResult {
    let dir = tempdir()?;
    let path = dir.path().join("approved");
    fs::create_dir(&path)?;
    let root = Root::approve_trusted(&path)?;
    fs::remove_dir(&path)?;
    assert!(
        matches!(root.reserve("file", Collision::Fail), Err(Error::Inspect { source, .. }) if source.kind() == io::ErrorKind::NotFound)
    );
    fs::create_dir(path)?;
    assert_eq!(root.reserve("file", Collision::Fail)?.name(), "file");
    Ok(())
}

#[test]
fn staged_hash_verification_publishes_only_the_selected_leaf() -> TestResult {
    use jd_download::integrity::{Digest, HashWriter};
    use sha2::{Digest as _, Sha256};

    let dir = tempdir()?;
    let root = Root::approve_trusted(dir.path())?;
    fs::write(root.path().join("out.dat"), b"original")?;
    let policy = Collision::Numbered { max_suffix: 1 };
    let bytes = b"verified offline payload";
    let len = bytes.len() as u64;
    let slot = root.reserve("out.dat", policy)?;
    let selected = slot.path().to_owned();
    let mut writer = HashWriter::new(slot.stage(len)?);
    writer.write_all(bytes)?;
    assert!(writer.finish(len, Digest::from([0; 32])).is_err());
    assert_eq!(fs::read_dir(root.path())?.count(), 1);
    let mut writer = HashWriter::new(root.reserve("out.dat", policy)?.stage(len)?);
    for chunk in bytes.chunks(3) {
        writer.write_all(chunk)?;
    }
    let digest: [u8; 32] = Sha256::digest(bytes).into();
    let staged = writer.finish(len, digest.into())?;
    assert_eq!(staged.reservation().name(), "out (1).dat");
    assert_eq!(staged.progress(), len);
    assert_eq!(fs::read_dir(root.path())?.count(), 2);
    assert!(!selected.try_exists()?);
    assert!(matches!(
        root.reserve("out.dat", policy),
        Err(Error::Occupied { .. })
    ));
    let published = staged.publish()?;
    assert_eq!(published, selected);
    assert_eq!(fs::read(published)?, bytes);
    assert_eq!(fs::read(root.path().join("out.dat"))?, b"original");
    assert_eq!(fs::read_dir(root.path())?.count(), 2);
    Ok(())
}

#[test]
fn abandoned_aborted_and_invalid_stages_release_the_same_name() -> TestResult {
    use jd_download::staging;
    let dir = tempdir()?;
    let root = Root::approve_trusted(dir.path())?;
    let start = || root.reserve("payload", Collision::Fail)?.stage(4);
    let mut dropped = start()?;
    dropped.write_all(b"ab")?;
    drop(dropped);
    let mut aborted = start()?;
    aborted.write_all(b"abcd")?;
    aborted.abort()?;
    let mut short = start()?;
    short.write_all(b"abc")?;
    assert!(matches!(
        short.publish(),
        Err(Error::Stage(staging::Error::Length {
            expected: 4,
            actual: 3
        }))
    ));
    let mut over = start()?;
    over.write_all(b"abcd")?;
    assert!(over.write_all(b"e").is_err());
    assert!(matches!(
        over.publish(),
        Err(Error::Stage(staging::Error::Poisoned))
    ));
    assert_eq!(fs::read_dir(root.path())?.count(), 0);
    let empty = root
        .reserve("payload", Collision::Fail)?
        .stage(0)?
        .publish()?;
    assert_eq!(fs::read(empty)?, b"");
    Ok(())
}

#[test]
fn late_external_writer_wins_without_suffix_drift_or_cleanup_of_user_data() -> TestResult {
    use jd_download::publish::PublishErrorKind;
    let dir = tempdir()?;
    let root = Root::approve_trusted(dir.path())?;
    let policy = Collision::Numbered { max_suffix: 8 };
    let mut staged = root.reserve("data", policy)?.stage(3)?;
    staged.write_all(b"new")?;
    let next = root.reserve("data", policy)?;
    assert_eq!(next.name(), "data (1)");
    let target = root.path().join("data");
    fs::write(&target, b"external")?;
    assert!(
        matches!(staged.publish(), Err(Error::Publish(PublishErrorKind::Occupied { path, attempts: 1 })) if path == target)
    );
    assert_eq!(fs::read(&target)?, b"external");
    assert_eq!(fs::read_dir(root.path())?.count(), 1);
    fs::rename(&target, root.path().join("external"))?;
    assert_eq!(root.reserve("data", policy)?.path(), target);
    Ok(())
}

#[cfg(unix)]
#[test]
fn late_dangling_symlink_is_not_followed_or_removed() -> TestResult {
    let dir = tempdir()?;
    let root = Root::approve_trusted(dir.path())?;
    let staged = root.reserve("empty", Collision::Fail)?.stage(0)?;
    let target = root.path().join("empty");
    std::os::unix::fs::symlink("missing", &target)?;
    assert!(matches!(staged.publish(), Err(Error::Publish(_))));
    assert_eq!(fs::read_link(&target)?, std::path::Path::new("missing"));
    assert_eq!(fs::read_dir(root.path())?.count(), 1);
    Ok(())
}

#[test]
fn missing_parent_before_staging_releases_claim_without_recreating_it() -> TestResult {
    let dir = tempdir()?;
    let path = dir.path().join("approved");
    fs::create_dir(&path)?;
    let root = Root::approve_trusted(&path)?;
    let slot = root.reserve("out", Collision::Fail)?;
    fs::remove_dir(&path)?;
    assert!(slot.stage(1).is_err());
    assert!(!path.try_exists()?);
    fs::create_dir(path)?;
    root.reserve("out", Collision::Fail)?.stage(0)?.abort()?;
    Ok(())
}

#[cfg(unix)]
#[test]
fn replaced_directory_link_is_rejected_before_creating_a_stage() -> TestResult {
    use std::os::unix::{ffi::OsStrExt, fs::symlink};
    let dir = tempdir()?;
    let path = if cfg!(target_vendor = "apple") {
        dir.path().join("approved-日本語")
    } else {
        dir.path()
            .join(std::ffi::OsStr::from_bytes(b"approved\xff"))
    };
    let moved = dir.path().join("moved");
    fs::create_dir(&path)?;
    let root = Root::approve_trusted(&path)?;
    let slot = root.reserve("out", Collision::Fail)?;
    fs::rename(&path, &moved)?;
    symlink(&moved, &path)?;
    assert!(matches!(slot.stage(1), Err(Error::NotDirectory(_))));
    assert_eq!(fs::read_dir(&moved)?.count(), 0);
    Ok(())
}

#[test]
fn racing_exclusive_creator_and_publication_leave_exactly_one_intact_file() -> TestResult {
    let dir = tempdir()?;
    let root = Root::approve_trusted(dir.path())?;
    for i in 0..16 {
        let mut staged = root.reserve("race", Collision::Fail)?.stage(4096)?;
        staged.write_all(&[i; 4096])?;
        let path = staged.reservation().path().to_owned();
        let gate = Barrier::new(2);
        let (published, created) = thread::scope(|scope| {
            let external = scope.spawn(|| {
                gate.wait();
                fs::File::create_new(&path)?.write_all(&[255; 4096])
            });
            gate.wait();
            (staged.publish(), external.join().expect("creator failed"))
        });
        match (published, created) {
            (Ok(actual), Err(e)) => {
                assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
                assert_eq!(actual, path);
                assert_eq!(fs::read(&path)?, [i; 4096]);
            }
            (Err(Error::Publish(_)), Ok(())) => assert_eq!(fs::read(&path)?, [255; 4096]),
            outcome => panic!("unexpected publication outcome: {outcome:?}"),
        }
        fs::rename(path, root.path().join(format!("winner-{i}")))?;
    }
    assert_eq!(fs::read_dir(root.path())?.count(), 16);
    Ok(())
}

#[test]
fn ensure_safe_subdir_creates_nested_and_rejects_escapes_symlinks_and_collisions()
-> Result<(), Box<dyn std::error::Error>> {
    let base = tempfile::tempdir()?;
    let outside = tempfile::tempdir()?;
    let state = base.path().join("state");
    let auth = base.path().join("downloads");
    fs::create_dir_all(&state)?;
    fs::create_dir_all(&auth)?;

    let created = jd_download::destination::ensure_safe_subdir(
        std::slice::from_ref(&auth),
        &state,
        &auth.join("Archives").join("2026"),
        Some(1024),
    )?;
    assert!(created.is_dir());
    assert!(created.starts_with(fs::canonicalize(&auth)?));

    let rel = jd_download::destination::ensure_safe_subdir(
        std::slice::from_ref(&auth),
        &state,
        std::path::Path::new("Relative/Sub"),
        None,
    )?;
    assert!(rel.is_dir());

    assert!(
        jd_download::destination::ensure_safe_subdir(
            std::slice::from_ref(&auth),
            &state,
            &auth.join("..").join("escape"),
            None,
        )
        .is_err()
    );
    assert!(
        jd_download::destination::ensure_safe_subdir(
            std::slice::from_ref(&auth),
            &state,
            &outside.path().join("missing"),
            None,
        )
        .is_err()
    );
    assert!(!outside.path().join("missing").exists());

    assert!(
        jd_download::destination::ensure_safe_subdir(
            std::slice::from_ref(&auth),
            &state,
            &state.join("inside"),
            None,
        )
        .is_err()
    );
    assert!(!state.join("inside").exists());

    let occupied = auth.join("existing-file");
    fs::write(&occupied, b"keep")?;
    assert!(
        jd_download::destination::ensure_safe_subdir(
            std::slice::from_ref(&auth),
            &state,
            &occupied.join("sub"),
            None,
        )
        .is_err()
    );
    assert_eq!(fs::read(&occupied)?, b"keep");

    assert!(
        jd_download::destination::ensure_safe_subdir(
            std::slice::from_ref(&auth),
            &state,
            &auth.join("CON").join("sub"),
            None,
        )
        .is_err()
    );

    #[cfg(unix)]
    {
        let link = auth.join("escape-link");
        std::os::unix::fs::symlink(outside.path(), &link)?;
        assert!(
            jd_download::destination::ensure_safe_subdir(
                std::slice::from_ref(&auth),
                &state,
                &link.join("created"),
                None,
            )
            .is_err()
        );
        assert!(!outside.path().join("created").exists());
    }

    Ok(())
}

#[test]
fn ensure_safe_subdir_handles_concurrent_creation() -> Result<(), Box<dyn std::error::Error>> {
    let base = tempfile::tempdir()?;
    let state = base.path().join("state");
    let auth = base.path().join("downloads");
    fs::create_dir_all(&state)?;
    fs::create_dir_all(&auth)?;
    let mut handles = Vec::new();
    for _ in 0..4 {
        let a = auth.clone();
        let s = state.clone();
        handles.push(std::thread::spawn(move || {
            jd_download::destination::ensure_safe_subdir(
                std::slice::from_ref(&a),
                &s,
                &a.join("Concurrent").join("Dir"),
                None,
            )
        }));
    }
    for h in handles {
        assert!(h.join().unwrap()?.is_dir());
    }
    Ok(())
}
