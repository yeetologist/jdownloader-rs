use std::{
    error::Error,
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::{Command, Output},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tempfile::tempdir;

type TestResult = Result<(), Box<dyn Error>>;

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_jd-cli"))
}

fn run_ok(state: &Path, args: &[&str]) -> Result<String, Box<dyn Error>> {
    let out = run_raw(state, args)?;
    assert!(
        out.status.success(),
        "args={args:?}\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn run_raw(state: &Path, args: &[&str]) -> Result<Output, Box<dyn Error>> {
    Ok(cli().arg("--state").arg(state).args(args).output()?)
}

fn spawn_throttled_server(
    payload: Arc<Vec<u8>>,
    stop: Arc<AtomicBool>,
) -> Result<(String, thread::JoinHandle<()>), Box<dyn Error>> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let addr = listener.local_addr()?;
    let handle = thread::spawn(move || {
        let mut workers = Vec::new();
        while !stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let data = Arc::clone(&payload);
                    let flag = Arc::clone(&stop);
                    workers.push(thread::spawn(move || {
                        serve_connection(stream, &data, &flag);
                    }));
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
        for w in workers {
            let _ = w.join();
        }
    });
    Ok((format!("http://127.0.0.1:{}", addr.port()), handle))
}

fn serve_connection(mut stream: TcpStream, payload: &[u8], stop: &AtomicBool) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut buf = [0u8; 2048];
    let Ok(n) = stream.read(&mut buf) else {
        return;
    };
    if n == 0 {
        return;
    }
    let req = String::from_utf8_lossy(&buf[..n]);
    let range = req.lines().find_map(|line| {
        let lower = line.to_ascii_lowercase();
        lower
            .strip_prefix("range: bytes=")
            .and_then(|spec| spec.split_once('-'))
            .and_then(|(s, e)| {
                let start = s.trim().parse::<usize>().ok()?;
                let end = if e.trim().is_empty() {
                    payload.len().saturating_sub(1)
                } else {
                    e.trim().parse::<usize>().ok()?
                };
                Some((start, end.min(payload.len().saturating_sub(1))))
            })
    });
    if let Some((start, end)) = range {
        let slice = &payload[start..=end];
        let header = format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nAccept-Ranges: bytes\r\nETag: \"pkg-test-v1\"\r\nConnection: close\r\n\r\n",
            slice.len(),
            start,
            end,
            payload.len()
        );
        if stream.write_all(header.as_bytes()).is_err() {
            return;
        }
        stream_chunked(&mut stream, slice, stop);
    } else {
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nETag: \"pkg-test-v1\"\r\nConnection: close\r\n\r\n",
            payload.len()
        );
        if stream.write_all(header.as_bytes()).is_err() {
            return;
        }
        stream_chunked(&mut stream, payload, stop);
    }
}

fn stream_chunked(stream: &mut TcpStream, data: &[u8], stop: &AtomicBool) {
    for chunk in data.chunks(4096) {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        if stream.write_all(chunk).is_err() {
            return;
        }
        let _ = stream.flush();
        thread::sleep(Duration::from_millis(8));
    }
}

fn wait_until_running(state: &Path, job_id: u64, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    let needle = format!("{job_id} Running ");
    while Instant::now() < deadline {
        if let Ok(out) = run_raw(state, &["status"])
            && out.status.success()
            && String::from_utf8_lossy(&out.stdout).contains(&needle)
        {
            return true;
        }
        thread::sleep(Duration::from_millis(25));
    }
    false
}

#[test]
fn running_package_rename_priority_and_pending_destination() -> TestResult {
    let dir = tempdir()?;
    let state = dir.path().join("state");
    let out1 = dir.path().join("out1");
    let out2 = dir.path().join("out2");
    fs::create_dir_all(&state)?;
    fs::create_dir_all(&out1)?;
    fs::create_dir_all(&out2)?;

    let payload: Arc<Vec<u8>> = Arc::new((0..160_000u32).map(|i| (i % 251) as u8).collect());
    let stop = Arc::new(AtomicBool::new(false));
    let (base_url, server) = spawn_throttled_server(Arc::clone(&payload), Arc::clone(&stop))?;

    run_ok(
        &state,
        &[
            "add-package",
            "ActivePkg",
            "--folder",
            out1.to_str().ok_or("path")?,
        ],
    )?;
    run_ok(
        &state,
        &[
            "add",
            &format!("{base_url}/first.bin"),
            "--output",
            out1.join("first.bin").to_str().ok_or("path")?,
        ],
    )?;
    run_ok(
        &state,
        &[
            "add",
            &format!("{base_url}/second.bin"),
            "--output",
            out1.join("second.bin").to_str().ok_or("path")?,
        ],
    )?;
    run_ok(&state, &["pkg", "assign", "ActivePkg", "1", "2"])?;

    let mut runner = cli()
        .arg("--state")
        .arg(&state)
        .args(["start", "--jobs", "1", "--connections", "1"])
        .spawn()?;

    assert!(wait_until_running(&state, 1, Duration::from_secs(5)));

    run_ok(&state, &["pkg", "rename", "ActivePkg", "RenamedLive"])?;
    run_ok(&state, &["pkg", "priority", "RenamedLive", "2"])?;

    let preview_json = run_ok(
        &state,
        &[
            "pkg",
            "destination",
            out2.to_str().ok_or("path")?,
            "RenamedLive",
            "--preview",
            "--json",
        ],
    )?;
    let preview: serde_json::Value = serde_json::from_str(&preview_json)?;
    assert_eq!(preview["movable"], 1);
    assert_eq!(preview["skipped_active"], 1);

    let apply_out = run_ok(
        &state,
        &[
            "pkg",
            "destination",
            out2.to_str().ok_or("path")?,
            "RenamedLive",
        ],
    )?;
    assert!(apply_out.contains("pending=1"));
    assert!(apply_out.contains("skipped_active=1"));

    let status = runner.wait()?;
    assert!(status.success());

    assert_eq!(fs::read(out1.join("first.bin"))?, *payload);
    assert_eq!(fs::read(out2.join("second.bin"))?, *payload);

    stop.store(true, Ordering::Relaxed);
    let _ = server.join();
    Ok(())
}

#[test]
fn running_package_safe_partial_migration_and_confirmed_delete() -> TestResult {
    let dir = tempdir()?;
    let state = dir.path().join("state");
    let out1 = dir.path().join("out1");
    let out3 = dir.path().join("out3");
    fs::create_dir_all(&state)?;
    fs::create_dir_all(&out1)?;
    fs::create_dir_all(&out3)?;

    let payload: Arc<Vec<u8>> = Arc::new((0..160_000u32).map(|i| (i % 251) as u8).collect());
    let stop = Arc::new(AtomicBool::new(false));
    let (base_url, server) = spawn_throttled_server(Arc::clone(&payload), Arc::clone(&stop))?;

    run_ok(
        &state,
        &[
            "add-package",
            "MigratePkg",
            "--folder",
            out1.to_str().ok_or("path")?,
        ],
    )?;
    run_ok(
        &state,
        &[
            "add",
            &format!("{base_url}/migrate.bin"),
            "--output",
            out1.join("migrate.bin").to_str().ok_or("path")?,
        ],
    )?;
    run_ok(&state, &["pkg", "assign", "MigratePkg", "1"])?;

    let mut runner = cli()
        .arg("--state")
        .arg(&state)
        .args(["start", "--jobs", "1", "--connections", "1"])
        .spawn()?;
    assert!(wait_until_running(&state, 1, Duration::from_secs(5)));

    let migrated = run_ok(
        &state,
        &[
            "pkg",
            "destination",
            out3.to_str().ok_or("path")?,
            "MigratePkg",
            "--pause-active",
            "--timeout-ms",
            "5000",
        ],
    )?;
    assert!(migrated.contains("partials=1"));
    assert!(migrated.contains("paused_active=1"));
    let _ = runner.wait()?;

    run_ok(&state, &["pkg", "resume", "MigratePkg"])?;
    run_ok(&state, &["start", "--jobs", "1", "--connections", "1"])?;
    assert_eq!(fs::read(out3.join("migrate.bin"))?, *payload);
    assert!(!out1.join("migrate.bin").exists());

    let unconfirmed_delete = run_raw(&state, &["pkg", "delete", "MigratePkg", "--with-jobs"])?;
    assert!(!unconfirmed_delete.status.success());
    let unconfirmed_files = run_raw(
        &state,
        &["pkg", "delete", "MigratePkg", "--delete-files", "--confirm"],
    )?;
    assert!(!unconfirmed_files.status.success());
    let deleted = run_ok(
        &state,
        &[
            "pkg",
            "delete",
            "MigratePkg",
            "--delete-files",
            "--confirm",
            "--confirm-files",
        ],
    )?;
    assert!(deleted.contains("files=1"));
    assert!(!out3.join("migrate.bin").exists());

    stop.store(true, Ordering::Relaxed);
    let _ = server.join();
    Ok(())
}
