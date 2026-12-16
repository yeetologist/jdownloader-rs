use jd_download::{
    catalog::State,
    checkpoint::JobId,
    monitor::{Monitor, events, status},
};
use std::{env, fs, io, path::Path, process::Command, thread, time::Duration};
use tempfile::tempdir;

#[test]
fn progress_and_transitions() -> io::Result<()> {
    let dir = tempdir()?;
    let root = dir.path().join("queue");
    assert_eq!(status(&root)?, "");
    let monitor = Monitor::open(&root)?;
    assert_eq!(events(&root)?, "");
    let job = JobId(7);
    monitor.update(job, State::Queued, 0, None)?;
    monitor.update(job, State::Running, 100, Some(20000))?;
    for n in 101..1000 {
        monitor.update(job, State::Running, n, Some(20000))?;
    }
    assert!(events(&root)?.lines().count() < 10);
    thread::sleep(Duration::from_millis(270));
    monitor.update(job, State::Running, 10000, Some(20000))?;
    let live = status(&root)?;
    assert!(live.starts_with("7 Running 10000/20000 bytes ("));
    assert!(!live.contains("(0 B/s"));
    assert!(live.ends_with("s)\n"));
    monitor.update(job, State::Paused, 10001, Some(20000))?;
    monitor.update(job, State::Running, 10001, Some(20000))?;
    assert!(status(&root)?.contains("0 B/s, ETA --"));
    monitor.update(job, State::Running, 20000, Some(20000))?;
    assert!(status(&root)?.contains("ETA 0s"));
    monitor.update(job, State::Completed, 20000, Some(20000))?;
    assert_eq!(
        status(&root)?,
        "7 Completed 20000/20000 bytes (0 B/s, ETA 0s)\n"
    );
    let history = events(&root)?;
    assert!(history.starts_with("7 Queued 0/--"));
    assert!(history.contains("7 Paused 10001/20000"));
    assert!(history.ends_with(&status(&root)?));
    Ok(())
}

#[test]
fn bounded_history_preserves_old_jobs_across_reopen() -> io::Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let monitor = Monitor::open(root)?;
    for n in 1..=160 {
        monitor.update(JobId(n), State::Queued, 0, None)?;
    }
    drop(monitor);
    let monitor = Monitor::open(root)?;
    monitor.update(JobId(2), State::Cancelled, 0, None)?;
    let history = events(root)?;
    assert_eq!(history.lines().count(), 128);
    assert!(history.starts_with("34 Queued "));
    assert!(history.lines().last().unwrap().starts_with("2 Cancelled "));
    let latest = status(root)?;
    assert_eq!(latest.lines().count(), 160);
    assert!(latest.starts_with("1 Queued "));
    assert!(latest.lines().nth(1).unwrap().starts_with("2 Cancelled "));
    Ok(())
}

fn check_snapshots(root: &Path) -> io::Result<()> {
    for _ in 0..200 {
        let latest = status(root)?;
        assert_eq!(latest.lines().count(), 8);
        let history = events(root)?;
        assert!((8..=128).contains(&history.lines().count()));
        for line in latest.lines().chain(history.lines()) {
            assert!(line.ends_with("/-- bytes (0 B/s, ETA --)"));
            assert!(!line.contains("://"));
        }
    }
    Ok(())
}

#[test]
fn concurrent_jobs_with_locked_queue() -> io::Result<()> {
    if let Some(root) = env::var_os("JD_TEST_MONITOR_READER") {
        return check_snapshots(Path::new(&root));
    }
    let dir = tempdir()?;
    let root = dir.path();
    let lock = fs::File::create(root.join("queue.lock"))?;
    lock.lock()?;
    let monitor = Monitor::open(root)?;
    for n in 1..=8 {
        monitor.update(JobId(n), State::Queued, 0, None)?;
    }
    let mut child = Command::new(env::current_exe()?)
        .args(["--exact", "concurrent_jobs_with_locked_queue"])
        .env("JD_TEST_MONITOR_READER", root)
        .spawn()?;
    thread::scope(|scope| {
        for n in 1..=8 {
            let worker = monitor.clone();
            scope.spawn(move || {
                for i in 0..32 {
                    let state = if i % 2 == 0 {
                        State::Running
                    } else {
                        State::Paused
                    };
                    worker.update(JobId(n), state, n * 100 + i, None).unwrap();
                }
            });
        }
    });
    assert!(child.wait()?.success());
    for (n, line) in (1..=8).zip(status(root)?.lines()) {
        assert!(line.starts_with(&format!("{n} Paused {n}31/--")));
    }
    assert_eq!(status(root)?.lines().count(), 8);
    Ok(())
}

#[test]
fn failed_publish_can_be_retried() -> io::Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let monitor = Monitor::open(root)?;
    let path = root.join("queue.snapshot");
    fs::create_dir(&path)?;
    assert!(monitor.update(JobId(1), State::Running, 1, None).is_err());
    fs::remove_dir(&path)?;
    monitor.update(JobId(2), State::Failed, 0, None)?;
    assert_eq!(status(root)?.lines().count(), 1);
    monitor.update(JobId(1), State::Running, 1, None)?;
    assert_eq!(events(root)?.lines().count(), 2);
    fs::write(path, "truncated")?;
    assert_eq!(status(root).unwrap_err().kind(), io::ErrorKind::InvalidData);
    Ok(())
}

#[test]
fn reset_and_unknown_length() -> io::Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let monitor = Monitor::open(root)?;
    let job = JobId(u64::MAX);
    monitor.update(job, State::Running, 0, None)?;
    monitor.update(job, State::Running, 5000, None)?;
    let latest = status(root)?;
    assert!(latest.contains("5000/-- bytes"));
    assert!(latest.contains("ETA --"));
    monitor.update(job, State::Running, 0, None)?;
    assert!(status(root)?.contains("0/-- bytes (0 B/s"));
    monitor.update(job, State::Running, 0, Some(100))?;
    assert!(monitor.update(job, State::Running, 101, Some(100)).is_err());
    assert!(status(root)?.contains("0/100 bytes"));
    monitor.update(job, State::Running, 100, Some(100))?;
    assert!(status(root)?.contains("100/100 bytes"));
    Ok(())
}

#[test]
fn removing_last_job_retains_events_across_reopen() -> io::Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let monitor = Monitor::open(root)?;
    monitor.update(JobId(1), State::Completed, 3, Some(3))?;
    monitor.update(JobId(2), State::Cancelled, 0, None)?;
    let before = events(root)?;
    monitor.remove(JobId(1))?;
    assert!(status(root)?.starts_with("2 Cancelled"));
    monitor.remove(JobId(2))?;
    let reopened = Monitor::open(root)?;
    assert_eq!(status(root)?, "");
    assert_eq!(events(root)?, before);
    reopened.update(JobId(3), State::Queued, 0, None)?;
    assert!(status(root)?.starts_with("3 Queued"));
    assert!(events(root)?.starts_with(&before));
    Ok(())
}
