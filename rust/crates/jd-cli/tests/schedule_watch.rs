use std::{
    fs,
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(20);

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

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn run(dir: &Path, args: &[&str]) -> io::Result<String> {
    let mut child = Process(
        cli(dir, args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?,
    );
    let status = wait(|| child.0.try_wait())?;
    let mut text = String::new();
    if let Some(mut out) = child.0.stdout.take() {
        out.read_to_string(&mut text)?;
    }
    let mut err_text = String::new();
    if let Some(mut err) = child.0.stderr.take() {
        err.read_to_string(&mut err_text)?;
    }
    assert!(status.success(), "{args:?} failed ({status}): {err_text}");
    Ok(text.trim().to_owned())
}

fn serve_payload(
    body: &'static [u8],
) -> io::Result<(u16, Arc<AtomicBool>, thread::JoinHandle<()>)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let handle = thread::spawn(move || {
        while !flag.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let _ = handle_http(stream, body);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });
    Ok((port, stop, handle))
}

fn handle_http(mut stream: TcpStream, body: &[u8]) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    let mut req = [0_u8; 2048];
    let _ = stream.read(&mut req)?;
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

#[test]
fn cli_manages_schedules_and_watch_roots() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let watch_dir = root.join("inbox");
    fs::create_dir_all(&watch_dir)?;

    let added = run(
        root,
        &[
            "schedule",
            "add",
            "--name",
            "morning-note",
            "--trigger",
            "once",
            "--at",
            "2099-08-01T08:00:00Z",
            "--tz",
            "UTC",
            "--action",
            "notify",
            "--title",
            "Morning",
            "--message",
            "Queue ready",
        ],
    )?;
    assert!(added.contains("added schedule #1"));

    let list = run(root, &["schedule", "list"])?;
    assert!(list.contains("morning-note"));

    let ticked = run(
        root,
        &[
            "schedule",
            "tick",
            "--now",
            "2099-08-01T08:00:15Z",
            "--boot-id",
            "cli-test",
        ],
    )?;
    assert!(ticked.contains("dispatched 1 schedule run(s)"));

    let notes = run(root, &["schedule", "notifications"])?;
    assert!(notes.contains("Morning"));
    assert!(notes.contains("Queue ready"));

    let ticked_again = run(
        root,
        &[
            "schedule",
            "tick",
            "--now",
            "2099-08-01T08:00:25Z",
            "--boot-id",
            "cli-test-2",
        ],
    )?;
    assert!(ticked_again.contains("dispatched 0 schedule run(s)"));

    run(root, &["schedule", "disable", "1"])?;
    run(root, &["schedule", "enable", "1"])?;
    run(root, &["schedule", "remove", "1"])?;

    let w_added = run(
        root,
        &[
            "watch",
            "add",
            watch_dir.to_str().unwrap(),
            "--stability",
            "0",
        ],
    )?;
    assert!(w_added.contains("added watch root #1"));
    assert!(run(root, &["watch", "list"])?.contains("inbox"));
    run(root, &["watch", "disable", "1"])?;
    run(root, &["watch", "enable", "1"])?;
    run(root, &["watch", "remove", "1"])?;
    Ok(())
}

#[test]
fn daemon_runs_watch_and_schedules_together_with_dedup_and_restart() -> io::Result<()> {
    const PAYLOAD: &[u8] = b"folder-watch-daemon-binary-payload-0123456789";
    let (port, stop_http, http_thread) = serve_payload(PAYLOAD)?;

    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let watch_dir = root.join("watch");
    let processed_dir = root.join("processed");
    let out_dir = root.join("downloads");
    fs::create_dir_all(&watch_dir)?;
    fs::create_dir_all(&out_dir)?;

    run(
        root,
        &[
            "watch",
            "add",
            watch_dir.to_str().unwrap(),
            "--mode",
            "direct-queue",
            "--processed",
            processed_dir.to_str().unwrap(),
            "--stability",
            "0",
        ],
    )?;

    run(
        root,
        &[
            "schedule",
            "add",
            "--name",
            "boot-notify",
            "--trigger",
            "startup",
            "--action",
            "notify",
            "--title",
            "DaemonUp",
            "--message",
            "Ready",
        ],
    )?;

    let mut daemon = Process(cli(root, &["daemon"]).spawn()?);
    wait(|| Ok((run(root, &["daemon-status"])? == "running").then_some(())))?;

    let crawl_content = format!(
        "packageName=WatchPkg\ndownloadFolder={}\nfilename=fetched.bin\ntext=http://127.0.0.1:{port}/payload.bin\ndeepAnalyseEnabled=true\n",
        out_dir.display()
    );
    fs::write(watch_dir.join("item.crawljob"), &crawl_content)?;
    fs::write(watch_dir.join("ignored.sh"), "#!/bin/sh\nexit 0\n")?;

    let downloaded = out_dir.join("fetched.bin");
    wait(|| {
        if downloaded.exists() && processed_dir.join("item.crawljob").exists() {
            Ok(Some(()))
        } else {
            Ok(None)
        }
    })?;
    assert_eq!(fs::read(&downloaded)?, PAYLOAD);
    assert!(watch_dir.join("ignored.sh").exists());

    let status = run(root, &["watch", "status"])?;
    assert!(status.contains("Imported"));
    assert!(status.contains("unsupported=1"));
    assert!(status.contains("Rejected"));

    let notes = run(root, &["schedule", "notifications"])?;
    assert!(notes.contains("DaemonUp"));

    fs::write(watch_dir.join("item.crawljob"), &crawl_content)?;
    wait(|| {
        if processed_dir.join("item.crawljob.1").exists() {
            Ok(Some(()))
        } else {
            Ok(None)
        }
    })?;

    let list_before = run(root, &["list"])?;
    assert_eq!(list_before.lines().count(), 1);

    run(root, &["daemon-stop"])?;
    let exit = wait(|| daemon.0.try_wait())?;
    assert!(exit.success());
    drop(daemon);

    let mut daemon2 = Process(cli(root, &["daemon"]).spawn()?);
    wait(|| Ok((run(root, &["daemon-status"])? == "running").then_some(())))?;
    wait(|| {
        let runs = run(root, &["schedule", "runs"])?;
        Ok((runs.lines().count() >= 2).then_some(()))
    })?;

    run(root, &["daemon-stop"])?;
    let exit2 = wait(|| daemon2.0.try_wait())?;
    assert!(exit2.success());

    let list_after = run(root, &["list"])?;
    assert_eq!(list_after.lines().count(), 1);

    stop_http.store(true, Ordering::Relaxed);
    let _ = http_thread.join();
    Ok(())
}

#[test]
fn new_watch_root_stages_in_linkgrabber_with_rules_destination_and_migration() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let watch_dir = root.join("watch");
    let dest_dir = root.join("dest");
    let state_dir = root.join("state");
    fs::create_dir_all(&watch_dir)?;
    fs::create_dir_all(&dest_dir)?;
    fs::create_dir_all(&state_dir)?;

    let rules_json = serde_json::json!({
        "schema_version": 1,
        "rules": [{
            "id": "deny-ads",
            "name": "Block ads",
            "kind": "deny_filter",
            "enabled": true,
            "op": "contains",
            "pattern": "blocked.example",
            "package_name": "",
            "folder": "",
            "rename": "",
            "priority": 0
        }]
    });
    fs::write(
        state_dir.join("collection-rules.json"),
        serde_json::to_vec_pretty(&rules_json).unwrap(),
    )?;

    let loop_fail = cli(
        root,
        &[
            "watch",
            "add",
            watch_dir.to_str().unwrap(),
            "--destination",
            watch_dir.to_str().unwrap(),
        ],
    )
    .output()?;
    assert!(!loop_fail.status.success());

    run(
        root,
        &[
            "watch",
            "add",
            watch_dir.to_str().unwrap(),
            "--destination",
            dest_dir.to_str().unwrap(),
            "--stability",
            "0",
        ],
    )?;

    let watch_json = run(root, &["watch", "list", "--json"])?;
    let roots: serde_json::Value = serde_json::from_str(&watch_json).unwrap();
    assert_eq!(roots[0]["import_mode"], "link_grabber");

    fs::write(
        watch_dir.join("batch.urls"),
        "http://127.0.0.1:9/ok-file.bin\nhttp://blocked.example/skip.bin\n",
    )?;

    let scan_json = run(root, &["watch", "scan", "--root", "1", "--json"])?;
    let scan: serde_json::Value = serde_json::from_str(&scan_json).unwrap();
    assert_eq!(scan["imported"], 1);

    let queue_list = run(root, &["list"])?;
    assert!(
        queue_list.is_empty(),
        "LinkGrabber mode must not queue downloads"
    );

    let links = run(root, &["links"])?;
    assert!(links.contains("http://127.0.0.1:9/ok-file.bin"));
    assert!(!links.contains("blocked.example"));

    let filtered = run(root, &["filtered"])?;
    assert!(filtered.contains("blocked.example"));

    run(root, &["add-link", "1"])?;
    let promoted = run(root, &["list"])?;
    assert!(promoted.contains(&dest_dir.join("ok-file.bin").display().to_string()));

    run(root, &["watch", "set-mode", "1", "direct-queue"])?;
    let migrated_json = run(root, &["watch", "list", "--json"])?;
    let migrated: serde_json::Value = serde_json::from_str(&migrated_json).unwrap();
    assert_eq!(migrated[0]["import_mode"], "direct_queue");
    Ok(())
}

#[test]
fn schedule_json_exposes_next_run_and_applies_speed_profile() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let state_dir = root.join("state");
    fs::create_dir_all(&state_dir)?;

    let profiles = serde_json::json!({
        "version": 1,
        "profiles": [{
            "name": "NightFast",
            "global_limit_bps": 512_000,
            "max_jobs": 4,
            "per_host": 2,
            "connections": 2
        }]
    });
    fs::write(
        state_dir.join("speed-profiles.json"),
        serde_json::to_vec_pretty(&profiles).unwrap(),
    )?;

    run(
        root,
        &[
            "schedule",
            "add",
            "--name",
            "night-profile",
            "--trigger",
            "daily",
            "--time",
            "23:30",
            "--tz",
            "UTC",
            "--missed",
            "run-once",
            "--max-delay",
            "1800",
            "--action",
            "profile",
            "--profile",
            "NightFast",
        ],
    )?;

    let list_json = run(root, &["schedule", "list", "--json"])?;
    let entries: serde_json::Value = serde_json::from_str(&list_json).unwrap();
    assert_eq!(entries[0]["name"], "night-profile");
    assert!(entries[0]["next_run_at"].as_str().is_some());

    let tick = run(
        root,
        &[
            "schedule",
            "tick",
            "--now",
            "2099-08-01T23:30:10Z",
            "--boot-id",
            "profile-test",
        ],
    )?;
    assert!(tick.contains("dispatched 1 schedule run(s)"));
    assert_eq!(
        fs::read_to_string(state_dir.join("bandwidth"))?.trim(),
        "512000"
    );

    let runs_json = run(root, &["schedule", "runs", "--json"])?;
    let runs: serde_json::Value = serde_json::from_str(&runs_json).unwrap();
    assert_eq!(runs.as_array().unwrap().len(), 1);
    assert!(runs[0]["detail"].as_str().unwrap().contains("NightFast"));
    Ok(())
}
