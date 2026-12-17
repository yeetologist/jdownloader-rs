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
