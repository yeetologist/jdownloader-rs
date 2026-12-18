use jd_download::{
    conflicts::{
        self, Conflicts, DEFAULT_FORCED, Decision, Error, Existing, IfExists, MAX_FORCED, Policy,
    },
    destination::{self, Root},
    staging::Stage,
};
use std::{fs, io::Write, path::Path};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn auto_rename_matches_java_find_free_auto_rename_name() {
    let all = |_: &str| true;
    for (name, expected) in [
        ("file.bin", "file_2.bin"),
        ("file_7.bin", "file_8.bin"),
        ("file_123456.bin", "file_123456_2.bin"),
        ("archive.tar.gz", "archive.tar_2.gz"),
        ("noext", "noext_2"),
        ("a..b", "a_2.b"),
        (".hidden", "_2.hidden"),
    ] {
        assert_eq!(
            conflicts::renamed(name, all).as_deref(),
            Some(expected),
            "{name}"
        );
    }
    let taken = |candidate: &str| candidate == "file_5.bin";
    assert_eq!(
        conflicts::renamed("file.bin", taken).as_deref(),
        Some("file_5.bin")
    );
    let late = |candidate: &str| candidate == "file_12.bin";
    assert_eq!(conflicts::renamed("file.bin", late), None);
}

#[test]
fn policy_defaults_follow_java_and_reject_invalid_files() -> TestResult {
    let dir = tempfile::tempdir()?;
    let policy = Policy::load(dir.path())?;
    assert_eq!(
        (policy.if_exists, policy.max_forced),
        (IfExists::Ask, DEFAULT_FORCED)
    );
    assert_eq!((DEFAULT_FORCED, MAX_FORCED), (5, 40));
    assert!(matches!(
        Policy::set_forced(dir.path(), 0),
        Err(Error::Forced)
    ));
    assert!(matches!(
        Policy::set_forced(dir.path(), 41),
        Err(Error::Forced)
    ));
    assert_eq!(Policy::set_forced(dir.path(), 40)?.max_forced, 40);
    assert_eq!(
        Policy::set_if_exists(dir.path(), IfExists::Rename)?.if_exists,
        IfExists::Rename
    );
    let file = dir.path().join(conflicts::POLICY_FILE);
    fs::write(&file, br#"{"version":2,"if_exists":"ask","max_forced":5}"#)?;
    assert!(matches!(
        Policy::load(dir.path()),
        Err(Error::Version(_, 2))
    ));
    fs::write(
        &file,
        br#"{"version":1,"if_exists":"overwrite","max_forced":5}"#,
    )?;
    assert!(matches!(Policy::load(dir.path()), Err(Error::Corrupt(_))));
    fs::write(&file, br#"{"version":1,"if_exists":"ask","max_forced":0}"#)?;
    assert!(matches!(Policy::load(dir.path()), Err(Error::Corrupt(_))));
    Ok(())
}

fn identity(path: &Path) -> Result<conflicts::Identity, Box<dyn std::error::Error>> {
    match Existing::of(path)? {
        Existing::File(found) => Ok(found),
        other => Err(format!("{other:?}").into()),
    }
}

#[test]
fn decisions_bind_to_the_recorded_file_and_reset_when_it_changes() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let path = root.join("taken.bin");
    fs::write(&path, b"original")?;
    let first = identity(&path)?;
    Conflicts::update(root, |list| {
        list.record(7, &path, Some(first), "file exists", 1)
    })?;
    assert!(Conflicts::update(root, |list| list.decide(8, Decision::Skip))?.is_none());
    assert!(Conflicts::update(root, |list| list.record(9, &path, None, "busy", 1)).is_ok());
    assert!(Conflicts::update(root, |list| list.decide(9, Decision::Replace))?.is_none());
    let decided = Conflicts::update(root, |list| list.decide(7, Decision::Replace))?;
    assert_eq!(decided.and_then(|c| c.decision), Some(Decision::Replace));
    let kept = Conflicts::update(root, |list| list.record(7, &path, Some(first), "again", 2))?;
    assert_eq!(kept.decision, None);
    fs::write(&path, b"changed!")?;
    let second = identity(&path)?;
    assert_ne!(first, second);
    let reset = Conflicts::update(root, |list| {
        list.record(7, &path, Some(second), "file exists", 3)
    })?;
    assert_eq!((reset.decision, reset.since_ms), (None, 3));
    assert_eq!(Conflicts::load(root)?.entries().len(), 2);
    fs::write(root.join(conflicts::FILE), b"[")?;
    assert!(matches!(Conflicts::load(root), Err(Error::Corrupt(_))));
    Ok(())
}

#[test]
fn symlinks_and_directories_are_unsafe_existing_files() -> TestResult {
    let dir = tempfile::tempdir()?;
    let target = dir.path().join("target");
    fs::write(&target, b"x")?;
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&target, &link)?;
    assert_eq!(Existing::of(&link)?, Existing::Unsafe);
    assert_eq!(Existing::of(dir.path())?, Existing::Unsafe);
    assert_eq!(Existing::of(&dir.path().join("missing"))?, Existing::Absent);
    Ok(())
}

fn staged(root: &Root, data: &[u8]) -> Result<tempfile::NamedTempFile, Box<dyn std::error::Error>> {
    let mut stage = Stage::new(root.path(), data.len() as u64)?;
    stage.write_all(data)?;
    Ok(stage.seal(data.len() as u64)?)
}

#[test]
fn confirmed_replacement_swaps_atomically_and_refuses_changed_files() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = Root::approve_trusted(dir.path())?;
    let path = root.path().join("file.bin");
    fs::write(&path, b"original")?;
    let confirmed = identity(&path)?;
    let slot = root.reserve_replacing("file.bin", confirmed)?;
    assert!(matches!(
        root.reserve_replacing("file.bin", confirmed),
        Err(destination::Error::Occupied { .. })
    ));
    assert_eq!(slot.publish(staged(&root, b"replacement")?)?, path);
    assert_eq!(fs::read(&path)?, b"replacement");
    drop(slot);
    let stale = root.reserve_replacing("file.bin", confirmed);
    assert!(matches!(stale, Err(destination::Error::Replaced(_))));
    let current = identity(&path)?;
    let slot = root.reserve_replacing("file.bin", current)?;
    fs::write(&path, b"edited by the user")?;
    assert!(matches!(
        slot.publish(staged(&root, b"late")?),
        Err(destination::Error::Replaced(_))
    ));
    assert_eq!(fs::read(&path)?, b"edited by the user");
    drop(slot);
    let slot = root.reserve_replacing("file.bin", identity(&path)?)?;
    fs::remove_file(&path)?;
    std::os::unix::fs::symlink(dir.path().join("elsewhere"), &path)?;
    assert!(matches!(
        slot.publish(staged(&root, b"late")?),
        Err(destination::Error::Replaced(_))
    ));
    assert!(fs::symlink_metadata(&path)?.file_type().is_symlink());
    Ok(())
}
