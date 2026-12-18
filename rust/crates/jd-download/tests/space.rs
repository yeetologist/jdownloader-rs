use jd_download::{
    space::{Shortage, check, ensure, used},
    transport::{Client, Timeouts},
};
use std::{fs, io, time::Duration};

#[test]
fn shortage_is_reported_as_storage_full() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    assert_eq!(
        check(10, 4),
        Err(Shortage {
            needed: 10,
            available: 4
        })
    );
    assert!(check(4, 4).is_ok());
    ensure(dir.path(), 0)?;
    let error = ensure(dir.path(), u64::MAX)
        .err()
        .ok_or(io::ErrorKind::Other)?;
    assert_eq!(error.kind(), io::ErrorKind::StorageFull);
    Ok(())
}

#[test]
fn used_counts_nested_staged_bytes() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    fs::create_dir(dir.path().join("range"))?;
    fs::write(dir.path().join("a"), b"abc")?;
    fs::write(dir.path().join("range/b"), b"de")?;
    assert_eq!(used(dir.path())?, 5);
    Ok(())
}

#[test]
fn zero_timeouts_are_rejected() {
    let zero = Timeouts {
        stall: Duration::ZERO,
        ..Timeouts::default()
    };
    assert!(Client::with_timeouts(zero).is_err());
    assert!(Client::with_timeouts(Timeouts::default()).is_ok());
}

#[test]
#[cfg(unix)]
fn same_device_demands_are_combined() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let nested = dir.path().join("nested");
    fs::create_dir(&nested)?;
    let groups = jd_download::space::combine(&[(dir.path(), 3), (&nested, u64::MAX)])?;
    assert_eq!(groups, [(0, u64::MAX)]);
    let available = fs4::available_space(dir.path())?;
    let half = available - available / 4;
    assert!(jd_download::space::ensure(dir.path(), half).is_ok());
    let error = jd_download::space::ensure_all(&[(dir.path(), half), (&nested, half)])
        .err()
        .ok_or(io::ErrorKind::Other)?;
    assert_eq!(error.kind(), io::ErrorKind::StorageFull);
    jd_download::space::ensure_all(&[(dir.path(), 1), (&nested, 1)])?;
    Ok(())
}

#[test]
fn missing_directory_fails_combined_check() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let missing = dir.path().join("missing");
    let error = jd_download::space::ensure_all(&[(dir.path(), 0), (&missing, 0)])
        .err()
        .ok_or(io::ErrorKind::Other)?;
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    Ok(())
}

#[test]
fn preallocation_extends_length_and_rejects_impossible_sizes() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(dir.path().join("part"))?;
    jd_download::space::preallocate(&file, 4096)?;
    assert_eq!(file.metadata()?.len(), 4096);
    jd_download::space::preallocate(&file, 0)?;
    assert_eq!(file.metadata()?.len(), 4096);
    let available = fs4::available_space(dir.path())?;
    let huge = available.saturating_add(1 << 40);
    if let Err(error) = jd_download::space::preallocate(&file, huge) {
        assert!(matches!(
            error.kind(),
            io::ErrorKind::StorageFull | io::ErrorKind::FileTooLarge
        ));
    }
    Ok(())
}
