use std::error::Error;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Output};
use std::thread;
use tempfile::tempdir;

type TestResult = Result<(), Box<dyn Error>>;

fn run_cli(state: &Path, args: &[&str]) -> Result<Output, Box<dyn Error>> {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_jd-cli"));
    cmd.arg("--state").arg(state).args(args);
    Ok(cmd.output()?)
}

fn spawn_file_server(body: Vec<u8>) -> Result<(String, thread::JoinHandle<()>), Box<dyn Error>> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let handle = thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut req = [0u8; 1024];
            let _ = stream.read(&mut req);
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    Ok((format!("http://127.0.0.1:{port}/sample.bin"), handle))
}

#[test]
fn cli_rules_crud_dry_run_power_consent_and_rejects_scripts() -> TestResult {
    let tmp = tempdir()?;
    let state = tmp.path().join("state");
    let approved = tmp.path().join("approved");
    fs::create_dir_all(&approved)?;

    let out = run_cli(
        &state,
        &["rules", "add-root", "inbox", &approved.to_string_lossy()],
    )?;
    assert!(out.status.success());

    let bad = run_cli(
        &state,
        &[
            "rules",
            "create",
            "--id",
            "bad-shell",
            "--name",
            "Forbidden",
            "--trigger",
            "file_completed",
            "--action",
            "shell:echo pwned",
        ],
    )?;
    assert!(!bad.status.success());
    let stderr = String::from_utf8_lossy(&bad.stderr);
    assert!(stderr.contains("arbitrary scripts or commands are forbidden"));

    let created = run_cli(
        &state,
        &[
            "rules",
            "create",
            "--id",
            "r1",
            "--name",
            "Notify completed",
            "--trigger",
            "file_completed",
            "--filename",
            "*.bin",
            "--action",
            "notify:Done:File saved",
        ],
    )?;
    assert!(created.status.success());

    let listed = run_cli(&state, &["rules", "list"])?;
    assert!(listed.status.success());
    let list_out = String::from_utf8_lossy(&listed.stdout);
    assert!(list_out.contains("rule r1 disabled FileCompleted"));

    assert!(
        run_cli(&state, &["rules", "enable", "r1"])?
            .status
            .success()
    );
    assert!(
        run_cli(&state, &["rules", "edit", "r1", "--name", "Renamed rule"])?
            .status
            .success()
    );

    let event_json = r#"{"trigger":"file_completed","dedup_key":"test-1","occurred_at_unix_secs":1700000000,"payload":{"filename":"movie.bin"}}"#;
    let tested = run_cli(&state, &["rules", "test", "r1", "--event-json", event_json])?;
    assert!(tested.status.success());
    let test_out = String::from_utf8_lossy(&tested.stdout);
    assert!(test_out.contains("\"matched\": true"));

    let dry = run_cli(&state, &["rules", "dry-run", "--event-json", event_json])?;
    assert!(dry.status.success());

    assert!(
        run_cli(&state, &["rules", "disable", "r1"])?
            .status
            .success()
    );
    assert!(run_cli(&state, &["rules", "recover"])?.status.success());
    assert!(
        run_cli(&state, &["rules", "remove", "r1"])?
            .status
            .success()
    );
    Ok(())
}

#[test]
fn cli_real_loopback_queue_download_triggers_safe_move_and_notify_rule() -> TestResult {
    let tmp = tempdir()?;
    let state = tmp.path().join("state");
    let downloads = tmp.path().join("downloads");
    let approved = tmp.path().join("approved");
    fs::create_dir_all(&downloads)?;
    fs::create_dir_all(&approved)?;

    assert!(
        run_cli(
            &state,
            &["rules", "add-root", "vault", &approved.to_string_lossy()],
        )?
        .status
        .success()
    );
    assert!(
        run_cli(
            &state,
            &[
                "rules",
                "create",
                "--id",
                "file-and-notify",
                "--name",
                "Move completed bin to vault",
                "--trigger",
                "file_completed",
                "--ext",
                "bin",
                "--action",
                "move:vault:sorted",
                "--action",
                "notify:Saved:Moved to vault",
                "--enabled",
            ],
        )?
        .status
        .success()
    );

    let payload = b"verified-loopback-payload".to_vec();
    let (url, server) = spawn_file_server(payload.clone())?;
    let dest = downloads.join("sample.bin");

    let added = run_cli(&state, &["add", &url, "--output", &dest.to_string_lossy()])?;
    assert!(added.status.success());

    let started = run_cli(&state, &["start"])?;
    let _ = server.join();
    assert!(
        started.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&started.stderr)
    );
    let stdout = String::from_utf8_lossy(&started.stdout);
    assert!(stdout.contains("automation notify: Saved - Moved to vault"));

    let moved = approved.join("sorted/sample.bin");
    assert!(moved.is_file());
    assert_eq!(fs::read(&moved)?, payload);
    assert!(!dest.exists());

    let history = run_cli(&state, &["rules", "history"])?;
    assert!(history.status.success());
    let hist_out = String::from_utf8_lossy(&history.stdout);
    assert!(hist_out.contains("file-and-notify"));
    assert!(hist_out.contains("succeeded"));
    Ok(())
}

#[test]
fn cli_power_consent_grant_status_revoke() -> TestResult {
    let tmp = tempdir()?;
    let state = tmp.path().join("state");
    let granted = run_cli(
        &state,
        &[
            "rules",
            "power-consent",
            "grant",
            "--mode",
            "standby",
            "--countdown",
            "30",
            "--note",
            "explicit test consent",
        ],
    )?;
    assert!(granted.status.success());
    let status = run_cli(&state, &["rules", "power-consent", "status"])?;
    assert!(status.status.success());
    assert!(String::from_utf8_lossy(&status.stdout).contains("\"enabled\": true"));
    assert!(
        run_cli(&state, &["rules", "power-consent", "revoke"])?
            .status
            .success()
    );
    Ok(())
}

#[tokio::test]
async fn pause_action_after_a_completed_download_pauses_the_live_queue() -> TestResult {
    use jd_download::live_queue::{LiveQueueStore, QueueCommand};
    let tmp = tempdir()?;
    let state = tmp.path().join("state");
    let out = tmp.path().join("sample.bin");
    let (url, server) = spawn_file_server(b"automation pause payload".to_vec())?;
    let created = run_cli(
        &state,
        &[
            "rules",
            "create",
            "--id",
            "pause-after",
            "--name",
            "Pause after file",
            "--trigger",
            "file_completed",
            "--action",
            "pause:quota reached",
            "--enabled",
        ],
    )?;
    assert!(created.status.success(), "{created:?}");
    assert!(
        run_cli(&state, &["add", &url, "--output", &out.to_string_lossy()])?
            .status
            .success()
    );
    let started = run_cli(&state, &["start"])?;
    assert!(started.status.success(), "{started:?}");
    server.join().map_err(|_| "server thread panicked")?;
    assert!(out.is_file());
    let (store, _lock) = LiveQueueStore::open_exclusive(&state.join("live_queue.db")).await?;
    let pending = store.pending_commands(8).await?;
    assert!(
        pending
            .iter()
            .any(|c| matches!(c.command, QueueCommand::GlobalPause))
    );
    Ok(())
}
