use jd_download::checkpoint::JobId;
use jd_download::live_queue::{LiveQueueStore, Priority, QueueCommand};
use std::{
    path::Path,
    process::{Command, Output},
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn cli(state: &Path, args: &[&str]) -> std::io::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_jd-cli"))
        .arg("--state")
        .arg(state)
        .args(args)
        .output()
}

#[tokio::test]
async fn open_store_does_not_block_other_processes_between_operations() -> TestResult {
    let dir = tempfile::tempdir()?;
    let state = dir.path().join("state");
    std::fs::create_dir_all(&state)?;
    let store = LiveQueueStore::open(&state.join("live_queue.db")).await?;
    store.ensure_job(JobId(1), "pkg", Priority::High).await?;
    let paused = cli(&state, &["queue", "pause"])?;
    assert!(
        paused.status.success(),
        "{}",
        String::from_utf8_lossy(&paused.stderr)
    );
    let status = cli(&state, &["queue", "status"])?;
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
    assert!(String::from_utf8_lossy(&status.stdout).contains("pending=1"));
    store.enqueue_command(&QueueCommand::GlobalResume).await?;
    assert_eq!(store.pending_commands(10).await?.len(), 2);
    Ok(())
}
