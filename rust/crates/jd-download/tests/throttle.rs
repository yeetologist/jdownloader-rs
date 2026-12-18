use jd_download::{
    checkpoint::JobId,
    throttle::{Body, Error, Limits, parse, set},
};
use jd_form::cancel::CancelToken;
use std::{
    fs,
    io::{self, Read},
    process::Command,
    sync::{Arc, Barrier},
    thread,
    time::{Duration, Instant},
};
use tempfile::tempdir;

const A: JobId = JobId(1);
const B: JobId = JobId(2);

#[test]
fn decimal_and_binary_byte_units() {
    for (rate, bytes) in [
        ("0", 0),
        ("7B", 7),
        ("2 KB", 2000),
        ("5MB", 5_000_000),
        ("2GB/s", 2_000_000_000),
        (" 3KiB ", 3072),
        ("8mib", 8 << 20),
        ("2GiB", 2 << 30),
        ("1TiB", 1 << 40),
        ("18446744073709551615", u64::MAX),
    ] {
        assert_eq!(parse(rate), Ok(bytes));
    }
    for invalid in ["", "B", "-2", "+2", "5MB extra", "3.2", "2xx", "∞"] {
        assert_eq!(parse(invalid), Err(Error::InvalidRate));
    }
    for overflow in ["18446744073709551616", "18446744073709551615KiB"] {
        assert_eq!(parse(overflow), Err(Error::Overflow));
    }
}

fn stream(limits: &Limits, id: JobId, token: CancelToken) -> Body {
    limits.wrap(id, Box::new(io::repeat(7)), token)
}

#[test]
fn unlimited_and_short_reads_preserve_bytes() -> io::Result<()> {
    let root = tempdir()?;
    let limits = Limits::open(root.path())?;
    let data: Vec<_> = (0..=255).cycle().take(65537).collect();
    let mut reader = limits.wrap(
        A,
        Box::new(io::Cursor::new(data.clone())),
        CancelToken::default(),
    );
    assert_eq!(reader.read(&mut [])?, 0);
    let mut output = Vec::new();
    reader.read_to_end(&mut output)?;
    assert_eq!(output, data);
    Ok(())
}

fn concurrent(scope: Option<JobId>, ids: [JobId; 2]) -> io::Result<()> {
    let root = tempdir()?;
    set(root.path(), scope, 1_000)?;
    let limits = Limits::open(root.path())?;
    let barrier = Arc::new(Barrier::new(2));
    let handles = ids.map(|id| {
        let limits = limits.clone();
        let barrier = Arc::clone(&barrier);
        thread::spawn(move || -> io::Result<Duration> {
            let mut reader = stream(&limits, id, CancelToken::default());
            barrier.wait();
            let now = Instant::now();
            reader.read_exact(&mut [0; 200])?;
            Ok(now.elapsed())
        })
    });
    for handle in handles {
        let time = handle
            .join()
            .map_err(|_| io::Error::other("reader failed"))??;
        assert!(time >= Duration::from_millis(310), "{time:?}");
        assert!(time < Duration::from_secs(3));
    }
    Ok(())
}

#[test]
fn different_jobs_share_global_capacity_fairly() -> io::Result<()> {
    concurrent(None, [A, B])
}

#[test]
fn segments_share_job_capacity_fairly() -> io::Result<()> {
    concurrent(Some(A), [A, A])
}

#[test]
fn slow_job_does_not_block_another_and_waits_are_cancellable() -> io::Result<()> {
    let root = tempdir()?;
    set(root.path(), None, 1000)?;
    set(root.path(), Some(A), 1)?;
    let limits = Limits::open(root.path())?;
    let token = CancelToken::default();
    let mut slow = stream(&limits, A, token.clone());
    let start = Instant::now();
    let handle = thread::spawn(move || slow.read(&mut [0; 1]));
    stream(&limits, B, CancelToken::default()).read_exact(&mut [0; 100])?;
    token.cancel();
    assert!(handle.join().is_ok_and(|result| result.is_err()));
    assert!(start.elapsed() < Duration::from_millis(900));
    Ok(())
}

#[test]
fn live_process_updates() -> io::Result<()> {
    const DIR: &str = "JD_TEST_THROTTLE_ROOT";
    if std::env::var_os(DIR).is_some() {
        let root = std::path::Path::new(".");
        set(root, None, 0)?;
        return set(root, Some(A), 0);
    }
    let root = tempdir()?;
    let limits = Limits::open(root.path())?;
    let token = CancelToken::default();
    let mut reader = stream(&limits, A, token.clone());
    reader.read_exact(&mut [0; 200])?;
    set(root.path(), None, 1)?;
    set(root.path(), Some(A), 1)?;
    thread::sleep(Duration::from_millis(70));
    let handle = thread::spawn(move || reader.read_exact(&mut [0; 200]));
    thread::sleep(Duration::from_millis(100));
    assert!(!handle.is_finished());
    let child = Command::new(std::env::current_exe()?)
        .args(["--exact", "live_process_updates"])
        .current_dir(root.path())
        .env(DIR, "child")
        .output()?;
    assert!(child.status.success());
    for _ in 0..100 {
        if handle.is_finished() {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    token.cancel();
    assert!(handle.join().is_ok_and(|result| result.is_ok()));
    Ok(())
}

#[test]
fn bad_settings_fail_closed() -> io::Result<()> {
    let root = tempdir()?;
    set(root.path(), Some(A), 5)?;
    let file = root.path().join("bandwidth-1");
    fs::write(&file, "bad")?;
    assert!(Limits::open(&file).is_err());
    let limits = Limits::open(root.path())?;
    let mut reader = stream(&limits, A, CancelToken::default());
    assert!(
        reader
            .read(&mut [0; 1])
            .is_err_and(|error| error.kind() == io::ErrorKind::InvalidData)
    );
    set(root.path(), Some(A), 0)?;
    reader.read_exact(&mut [0; 2])?;
    Ok(())
}
