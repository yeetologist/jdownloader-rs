use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::Path,
    process::{Command, Output},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

fn cli(state: &Path, args: &[&str]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_jd-cli"));
    cmd.arg("--state").arg(state).args(args);
    cmd.output().unwrap_or_else(|_| std::process::abort())
}

fn ok_stdout(state: &Path, args: &[&str]) -> String {
    let out = cli(state, args);
    assert!(
        out.status.success(),
        "args={args:?} stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

struct Loopback {
    addr: String,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl Loopback {
    fn start(payload: Vec<u8>) -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = format!("http://{}", listener.local_addr()?);
        let _ = listener.set_nonblocking(true);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            while !stop_flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let mut buf = [0u8; 2048];
                        let n = stream.read(&mut buf).unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]);
                        if req.contains("GET /missing") {
                            let _ = stream.write_all(
                                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                            );
                        } else {
                            let head = format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                payload.len()
                            );
                            let _ = stream.write_all(head.as_bytes());
                            let _ = stream.write_all(&payload);
                        }
                        let _ = stream.flush();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });
        Ok(Self {
            addr,
            stop,
            handle: Some(handle),
        })
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[test]
fn end_to_end_history_missing_redownload_and_retention() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let state = dir.path().join("state");
    let downloads = dir.path().join("downloads");
    fs::create_dir_all(&state)?;
    fs::create_dir_all(&downloads)?;

    let payload = vec![b'A'; 4096];
    let server = Loopback::start(payload.clone())?;
    let dest = downloads.join("sample.bin");
    let url = format!("{}/files/sample.bin", server.addr);

    ok_stdout(
        &state,
        &[
            "add-package",
            "PackOne",
            "--folder",
            &downloads.to_string_lossy(),
        ],
    );
    ok_stdout(&state, &["add", &url, "--package", "PackOne"]);
    ok_stdout(&state, &["start"]);
    assert_eq!(fs::read(&dest)?, payload);

    let json_text = ok_stdout(
        &state,
        &[
            "history",
            "--json",
            "--check-presence",
            "--package",
            "PackOne",
            "--filename",
            "sample.bin",
        ],
    );
    let parsed: serde_json::Value = serde_json::from_str(&json_text)?;
    assert_eq!(parsed["matched_count"], 1);
    assert_eq!(parsed["items"][0]["presence"], "present");
    assert_eq!(parsed["items"][0]["record"]["size_bytes"], 4096);
    assert_eq!(parsed["items"][0]["record"]["provider"], "direct");

    fs::remove_file(&dest)?;
    let missing_json = ok_stdout(&state, &["history", "--json", "--missing"]);
    let missing: serde_json::Value = serde_json::from_str(&missing_json)?;
    assert_eq!(missing["matched_count"], 1);
    assert_eq!(missing["items"][0]["presence"], "missing");

    let redl = ok_stdout(&state, &["history", "redownload", "1"]);
    assert!(redl.contains("Queued"), "redl={redl}");
    ok_stdout(&state, &["start"]);
    assert_eq!(fs::read(downloads.join("sample (1).bin"))?, payload);

    ok_stdout(
        &state,
        &[
            "history",
            "policy",
            "--mode",
            "max-entries",
            "--max-entries",
            "1",
        ],
    );
    let pruned = ok_stdout(&state, &["history", "prune"]);
    assert!(pruned.contains("pruned 1"), "pruned={pruned}");
    let after_json = ok_stdout(&state, &["history", "--json"]);
    let after: serde_json::Value = serde_json::from_str(&after_json)?;
    assert_eq!(after["total_records"], 1);
    Ok(())
}

#[test]
fn end_to_end_profiles_disk_and_troubleshoot() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let state = dir.path().join("state");
    let downloads = dir.path().join("downloads");
    fs::create_dir_all(&state)?;
    fs::create_dir_all(&downloads)?;

    ok_stdout(
        &state,
        &[
            "profile",
            "save",
            "Night",
            "--speed",
            "500KB/s",
            "--jobs",
            "50",
            "--per-host",
            "8",
            "--connections",
            "12",
        ],
    );
    ok_stdout(
        &state,
        &[
            "profile",
            "host",
            "Night",
            "pixeldrain",
            "--speed",
            "100KB/s",
            "--per-host",
            "10",
            "--connections",
            "8",
        ],
    );
    ok_stdout(&state, &["profile", "activate", "Night"]);

    let resolved = ok_stdout(
        &state,
        &[
            "profile",
            "resolve",
            "https://pixeldrain.com/u/test999",
            "--json",
        ],
    );
    let eff: serde_json::Value = serde_json::from_str(&resolved)?;
    assert_eq!(eff["effective_jobs"], 40);
    assert_eq!(eff["effective_per_host"], 5);
    assert_eq!(eff["effective_connections"], 1);
    assert_eq!(eff["effective_speed_bps"], 100_000);
    assert_eq!(eff["clamped_by_provider"], true);

    let server = Loopback::start(vec![b'B'; 2048])?;
    let fail_dest = downloads.join("missing.bin");
    let fail_url = format!("{}/missing", server.addr);
    ok_stdout(
        &state,
        &["add", &fail_url, "--output", &fail_dest.to_string_lossy()],
    );

    let disk_before = ok_stdout(&state, &["disk", "--json"]);
    let disk_val: serde_json::Value = serde_json::from_str(&disk_before)?;
    assert_eq!(disk_val["total_unknown_size_jobs"], 1);
    assert!(
        disk_val["volumes"][0]["available_bytes"]
            .as_u64()
            .unwrap_or(0)
            > 0
    );

    let start_out = cli(&state, &["start"]);
    assert!(!start_out.status.success());

    let future_ms = jd_download::insights::history::now_ms() + 60_000;
    fs::write(
        state.join("waits.json"),
        format!(
            r#"{{"version":1,"entries":[{{"scope":{{"host":"bunkr.sk"}},"cause":"host-unavailable","since_ms":1000,"until_ms":{future_ms},"detail":"http-502","retries":1}}]}}"#
        ),
    )?;

    let tr_json = ok_stdout(&state, &["troubleshoot", "--json"]);
    let tr_val: serde_json::Value = serde_json::from_str(&tr_json)?;
    assert_eq!(tr_val["items"].as_array().map_or(0, Vec::len), 1);
    assert_eq!(tr_val["host_cooldowns"].as_array().map_or(0, Vec::len), 1);

    let exported = ok_stdout(&state, &["troubleshoot", "--export"]);
    assert!(exported.contains("sanitized"));
    assert!(exported.contains("bunkr.sk"));

    ok_stdout(&state, &["profile", "deactivate"]);
    let after_deact = ok_stdout(
        &state,
        &[
            "profile",
            "resolve",
            "https://pixeldrain.com/u/test999",
            "--json",
        ],
    );
    let eff2: serde_json::Value = serde_json::from_str(&after_deact)?;
    assert!(eff2["profile_name"].is_null());
    assert_eq!(eff2["effective_jobs"], 3);
    assert_eq!(eff2["effective_connections"], 1);
    Ok(())
}
