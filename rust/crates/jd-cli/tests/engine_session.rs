use jd_download::live_queue::{LimitsPatch, LiveQueueStore, QueueCommand};
use std::{
    fs,
    io::{self, Read},
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(15);

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn cli(dir: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_jd-cli"));
    command
        .current_dir(dir)
        .args(["--state", "state"])
        .args(args);
    command
}

fn wait<T>(mut check: impl FnMut() -> io::Result<Option<T>>) -> io::Result<T> {
    let deadline = Instant::now() + TIMEOUT;
    while Instant::now() < deadline {
        if let Some(value) = check()? {
            return Ok(value);
        }
        thread::sleep(Duration::from_millis(50));
    }
    Err(io::ErrorKind::TimedOut.into())
}

fn run(dir: &Path, args: &[&str]) -> io::Result<String> {
    let mut child = Process(cli(dir, args).stdout(Stdio::piped()).spawn()?);
    let status = wait(|| child.0.try_wait())?;
    assert!(status.success(), "{args:?}: {status}");
    let mut text = String::new();
    child
        .0
        .stdout
        .take()
        .ok_or(io::ErrorKind::BrokenPipe)?
        .read_to_string(&mut text)?;
    Ok(text.trim().to_owned())
}

fn daemon(dir: &Path, args: &[&str]) -> io::Result<Process> {
    let child = Process(cli(dir, args).stdout(Stdio::null()).spawn()?);
    wait(|| Ok((run(dir, &["daemon-status"])? == "running").then_some(())))?;
    Ok(child)
}

fn stop(dir: &Path, child: &mut Process) -> io::Result<()> {
    run(dir, &["daemon-stop"])?;
    assert!(wait(|| child.0.try_wait())?.success());
    Ok(())
}

fn bandwidth(dir: &Path, expected: &str) -> io::Result<()> {
    let path = dir.join("state/bandwidth");
    wait(|| {
        Ok(fs::read_to_string(&path)
            .is_ok_and(|v| v.trim() == expected)
            .then_some(()))
    })
}

#[tokio::test]
async fn restart_after_pause_restores_the_regular_limit() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir_all(root.join("state"))?;
    let db = root.join("state/live_queue.db");
    let mut first = daemon(root, &["daemon"])?;
    LiveQueueStore::submit(
        &db,
        &QueueCommand::SetLimits {
            patch: LimitsPatch {
                bandwidth: Some(200_000),
                bandwidth_enabled: Some(true),
                pause_speed: None,
                max_jobs: None,
                max_per_host: None,
                max_connections: None,
            },
        },
    )
    .await?;
    bandwidth(root, "200000")?;
    run(root, &["queue", "pause"])?;
    bandwidth(root, "10240")?;
    stop(root, &mut first)?;
    let mut second = daemon(root, &["daemon"])?;
    bandwidth(root, "200000")?;
    run(root, &["queue", "pause"])?;
    bandwidth(root, "10240")?;
    run(root, &["queue", "resume"])?;
    bandwidth(root, "200000")?;
    stop(root, &mut second)?;
    Ok(())
}

#[test]
fn auto_start_follows_how_the_previous_session_ended() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir_all(root.join("state"))?;
    assert_eq!(run(root, &["daemon", "--auto"])?, "stopped");
    assert_eq!(run(root, &["daemon-status"])?, "stopped");
    let mut crashed = daemon(root, &["daemon"])?;
    crashed.0.kill()?;
    crashed.0.wait()?;
    let mut resumed = daemon(root, &["daemon", "--auto"])?;
    assert_eq!(run(root, &["daemon", "--auto"])?, "running");
    stop(root, &mut resumed)?;
    assert_eq!(run(root, &["daemon", "--auto"])?, "stopped");
    let mut explicit = daemon(root, &["daemon"])?;
    run(root, &["queue", "stop-safe"])?;
    wait(|| {
        Ok(fs::read_to_string(root.join("state/engine-session.json"))
            .is_ok_and(|s| s.contains("\"running\":false"))
            .then_some(()))
    })?;
    explicit.0.kill()?;
    explicit.0.wait()?;
    assert_eq!(run(root, &["daemon", "--auto"])?, "stopped");
    Ok(())
}
