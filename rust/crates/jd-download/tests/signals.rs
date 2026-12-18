use jd_download::{
    signals::{Signal, clear, pending, send, watch},
    writecancel::{Failure, Stage, copy},
};
use jd_form::cancel::CancelToken;
use std::{
    env, fs,
    io::{self, Write},
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};
use tempfile::tempdir;

fn wait_for_stop(token: &CancelToken) -> io::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !token.is_cancelled() {
        if Instant::now() >= deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

struct PauseAfterWrite<'a> {
    job: &'a Path,
    token: &'a CancelToken,
    bytes: Vec<u8>,
}

impl Write for PauseAfterWrite<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.bytes.write(buf)?;
        let child = Command::new(env::current_exe()?)
            .args(["--exact", "pause_during_copy_and_restart"])
            .env("JD_TEST_PAUSE_JOB", self.job)
            .output()?;
        if !child.status.success() {
            return Err(io::Error::other("pause sender failed"));
        }
        wait_for_stop(self.token)?;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn pause_during_copy_and_restart() -> Result<(), Box<dyn std::error::Error>> {
    if let Some(job) = env::var_os("JD_TEST_PAUSE_JOB") {
        return Ok(send(Path::new(&job), Signal::Pause)?);
    }
    let dir = tempdir()?;
    let job = dir.path();
    let token = CancelToken::default();
    let guard = watch(job, token.clone())?;
    let source = vec![0x5a; 32_768];
    let mut sink = PauseAfterWrite {
        job,
        token: &token,
        bytes: Vec::new(),
    };
    let failure = copy(
        &mut source.as_slice(),
        &mut sink,
        source.len() as u64,
        token.clone(),
    )
    .unwrap_err();
    assert!(matches!(failure.kind, Failure::Cancelled(Stage::Read)));
    assert_eq!(failure.written, sink.bytes.len() as u64);
    assert!(failure.written > 0 && failure.written < source.len() as u64);
    drop(guard);
    assert_eq!(pending(job)?, Some(Signal::Pause));
    let restarted = CancelToken::default();
    let guard = watch(job, restarted.clone())?;
    assert!(restarted.is_cancelled());
    drop(guard);
    clear(job)?;
    let resumed = CancelToken::default();
    let _guard = watch(job, resumed.clone())?;
    let mut remaining = &source[sink.bytes.len()..];
    let limit = remaining.len() as u64;
    assert_eq!(
        copy(&mut remaining, &mut sink.bytes, limit, resumed)?,
        limit
    );
    assert_eq!(sink.bytes, source);
    Ok(())
}

#[test]
fn cancel_dominates_in_both_orders_and_is_job_local() -> io::Result<()> {
    let first = tempdir()?;
    let second = tempdir()?;
    let job = first.path();
    let token = CancelToken::default();
    let _guard = watch(job, token.clone())?;
    send(job, Signal::Cancel)?;
    wait_for_stop(&token)?;
    send(job, Signal::Pause)?;
    assert_eq!(pending(job)?, Some(Signal::Cancel));
    clear(job)?;
    assert_eq!(pending(job)?, None);
    for signal in [Signal::Pause, Signal::Cancel] {
        send(job, signal)?;
        send(job, signal)?;
        assert_eq!(pending(job)?, Some(signal));
    }
    assert_eq!(pending(second.path())?, None);
    clear(job)?;
    clear(job)?;
    assert!(fs::read_dir(job)?.next().is_none());
    Ok(())
}

#[test]
fn dropping_idle_guards_joins_workers_promptly() -> io::Result<()> {
    let dir = tempdir()?;
    let token = CancelToken::default();
    let start = Instant::now();
    for _ in 0..32 {
        drop(watch(dir.path(), token.clone())?);
    }
    assert!(start.elapsed() < Duration::from_secs(1));
    send(dir.path(), Signal::Cancel)?;
    thread::sleep(Duration::from_millis(150));
    assert!(!token.is_cancelled());
    Ok(())
}

#[test]
fn poll_failure_stops_copy_without_overwriting_unexpected_data() -> io::Result<()> {
    let dir = tempdir()?;
    let token = CancelToken::default();
    let job = dir.path();
    let _guard = watch(job, token.clone())?;
    let path = job.join("pause.signal");
    fs::write(&path, b"unexpected")?;
    wait_for_stop(&token)?;
    assert!(send(job, Signal::Pause).is_err());
    assert!(clear(job).is_err());
    assert!(watch(job, CancelToken::default()).is_err());
    assert_eq!(fs::read(path)?, b"unexpected");
    Ok(())
}

#[cfg(unix)]
#[test]
fn symlinks_never_redirect_signals() -> io::Result<()> {
    use std::os::unix::fs::symlink;
    let dir = tempdir()?;
    let outside = tempdir()?;
    let linked_job = dir.path().join("linked");
    symlink(outside.path(), &linked_job)?;
    assert!(send(&linked_job, Signal::Cancel).is_err());
    assert!(send(&linked_job.join(""), Signal::Cancel).is_err());
    assert!(fs::read_dir(outside.path())?.next().is_none());
    let marker = dir.path().join("cancel.signal");
    let target = outside.path().join("external");
    symlink(&target, &marker)?;
    for exists in [false, true] {
        if exists {
            fs::write(&target, [])?;
        }
        assert!(send(dir.path(), Signal::Cancel).is_err());
        assert!(pending(dir.path()).is_err());
        assert!(clear(dir.path()).is_err());
        assert!(marker.is_symlink());
        assert_eq!(target.try_exists()?, exists);
    }
    Ok(())
}
