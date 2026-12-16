use jd_download::{
    destination::{Error, Reservation, Root},
    publish::{Collision, NameError, validate_name},
};
use std::{collections::BTreeSet, fs, io, sync::Barrier, thread};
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
