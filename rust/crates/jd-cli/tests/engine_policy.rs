use std::{
    collections::HashMap,
    fs,
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::{Child, Command, Output, Stdio},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(30);
const PAYLOAD: &[u8] = b"engine-policy-synthetic-payload";
const ORIGINAL: &[u8] = b"original-user-file";
const PAYLOAD_SHA: &str = "5071a6a3666280547fd25f586f3a1b1214a92a0fda47bf4a55bc6cac090e568c";
const ORIGINAL_SHA: &str = "a767b4aad744640c6b8ecdf486399ef755164fe653854562a25e805b87668a58";

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[derive(Clone, Default)]
struct Server {
    hits: Arc<Mutex<HashMap<String, usize>>>,
    held: Arc<AtomicBool>,
    active: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
    port: u16,
}

impl Server {
    fn start() -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let server = Self {
            port: listener.local_addr()?.port(),
            ..Self::default()
        };
        let shared = server.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let worker = shared.clone();
                thread::spawn(move || worker.reply(stream));
            }
        });
        Ok(server)
    }

    fn hits(&self, path: &str) -> usize {
        *self
            .hits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(path)
            .unwrap_or(&0)
    }

    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    fn reply(&self, mut stream: TcpStream) -> io::Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        let mut buf = [0u8; 4096];
        let mut len = 0;
        while !buf[..len].windows(4).any(|w| w == b"\r\n\r\n") && len < buf.len() {
            let n = stream.read(&mut buf[len..])?;
            if n == 0 {
                break;
            }
            len += n;
        }
        let text = String::from_utf8_lossy(&buf[..len]);
        let path = text.split_whitespace().nth(1).unwrap_or("/").to_owned();
        *self
            .hits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(path.clone())
            .or_default() += 1;
        let now = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(now, Ordering::SeqCst);
        if path.starts_with("/slow") {
            let deadline = Instant::now() + TIMEOUT;
            while self.held.load(Ordering::SeqCst) && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(10));
            }
        }
        self.active.fetch_sub(1, Ordering::SeqCst);
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            PAYLOAD.len()
        );
        stream.write_all(header.as_bytes())?;
        stream.write_all(PAYLOAD)?;
        stream.flush()
    }
}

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

fn output(dir: &Path, args: &[&str]) -> io::Result<Output> {
    cli(dir, args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
}

fn run(dir: &Path, args: &[&str]) -> io::Result<String> {
    let out = output(dir, args)?;
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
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

fn daemon(dir: &Path) -> io::Result<Process> {
    let child = Process(cli(dir, &["daemon"]).spawn()?);
    wait(|| Ok((run(dir, &["daemon-status"])? == "running").then_some(())))?;
    Ok(child)
}

fn stop(dir: &Path, child: &mut Process) -> io::Result<()> {
    run(dir, &["daemon-stop"])?;
    assert!(wait(|| child.0.try_wait())?.success());
    Ok(())
}

fn add(dir: &Path, server: &Server, name: &str, extra: &[&str]) -> io::Result<u64> {
    let out = dir.join("out").join(name);
    let url = server.url(&format!("/{name}"));
    let mut args = vec!["add", url.as_str(), "--output"];
    let out = out.to_string_lossy();
    args.push(&out);
    args.extend(extra);
    let text = run(dir, &args)?;
    text.split_whitespace()
        .next()
        .and_then(|id| id.parse().ok())
        .ok_or_else(|| io::Error::other(text))
}

fn state(dir: &Path, id: u64) -> io::Result<String> {
    let list = run(dir, &["list"])?;
    Ok(list
        .lines()
        .find(|l| l.split_whitespace().next() == Some(&id.to_string()))
        .and_then(|l| l.split_whitespace().nth(1))
        .unwrap_or("")
        .to_owned())
}

fn conflicts(dir: &Path) -> io::Result<serde_json::Value> {
    serde_json::from_str(&run(dir, &["conflicts", "--json"])?).map_err(io::Error::other)
}

fn setup() -> io::Result<(tempfile::TempDir, Server)> {
    let dir = tempfile::tempdir()?;
    fs::create_dir_all(dir.path().join("state"))?;
    fs::create_dir_all(dir.path().join("out"))?;
    Ok((dir, Server::start()?))
}

#[test]
fn daemon_asks_without_contacting_the_server_and_applies_a_rename_decision() -> TestResult {
    let (dir, server) = setup()?;
    let root = dir.path();
    let taken = add(root, &server, "taken.bin", &[])?;
    fs::write(root.join("out/taken.bin"), ORIGINAL)?;
    let free = add(root, &server, "free.bin", &[])?;
    let mut daemon = daemon(root)?;
    wait(|| Ok((state(root, free)? == "Completed").then_some(())))?;
    let listed = wait(|| {
        let listed = conflicts(root)?;
        Ok((listed["conflicts"].as_array().is_some_and(|c| c.len() == 1)).then_some(listed))
    })?;
    let entry = &listed["conflicts"][0];
    assert_eq!(entry["job"], taken);
    assert_eq!(entry["decision"], serde_json::Value::Null);
    assert_eq!(entry["size"], ORIGINAL.len());
    assert_eq!(entry["detail"], "file exists");
    assert_eq!(state(root, taken)?, "Queued");
    assert_eq!(server.hits("/taken.bin"), 0);
    let refused = output(root, &["conflicts", &taken.to_string(), "replace"])?;
    assert!(!refused.status.success());
    assert_eq!(
        run(root, &["conflicts", &taken.to_string(), "rename"])?,
        format!("{taken} Queued rename")
    );
    wait(|| Ok((state(root, taken)? == "Completed").then_some(())))?;
    assert_eq!(fs::read(root.join("out/taken.bin"))?, ORIGINAL);
    assert_eq!(fs::read(root.join("out/taken_2.bin"))?, PAYLOAD);
    assert_eq!(conflicts(root)?["conflicts"], serde_json::json!([]));
    stop(root, &mut daemon)?;
    Ok(())
}

#[test]
fn one_shot_start_fails_closed_and_decisions_requeue_the_job() -> TestResult {
    let (dir, server) = setup()?;
    let root = dir.path();
    let job = add(root, &server, "keep.bin", &[])?;
    let path = root.join("out/keep.bin");
    fs::write(&path, ORIGINAL)?;
    let first = output(root, &["start"])?;
    assert!(!first.status.success());
    assert!(String::from_utf8_lossy(&first.stderr).contains("already exists and was kept"));
    assert_eq!(state(root, job)?, "Failed");
    assert_eq!(server.hits("/keep.bin"), 0);
    assert!(run(root, &["logs"])?.contains("destination\texists"));
    assert_eq!(
        run(root, &["conflicts", &job.to_string(), "skip"])?,
        format!("{job} Queued skip")
    );
    let skipped = output(root, &["start"])?;
    assert!(
        String::from_utf8_lossy(&skipped.stderr).contains("skipped by the existing-file policy")
    );
    assert_eq!(fs::read(&path)?, ORIGINAL);
    assert_eq!(server.hits("/keep.bin"), 0);
    assert!(output(root, &["start"])?.status.success());
    assert_eq!(
        run(root, &["resume", &job.to_string()])?,
        format!("{job} Queued")
    );
    assert!(!output(root, &["start"])?.status.success());
    assert_eq!(
        run(
            root,
            &["conflicts", &job.to_string(), "replace", "--confirm"]
        )?,
        format!("{job} Queued replace")
    );
    run(root, &["start"])?;
    assert_eq!(fs::read(&path)?, PAYLOAD);
    assert_eq!(state(root, job)?, "Completed");
    assert_eq!(server.hits("/keep.bin"), 1);
    Ok(())
}

#[test]
fn replacement_is_refused_when_the_confirmed_file_changed() -> TestResult {
    let (dir, server) = setup()?;
    let root = dir.path();
    let job = add(root, &server, "moving.bin", &[])?;
    let path = root.join("out/moving.bin");
    fs::write(&path, ORIGINAL)?;
    assert!(!output(root, &["start"])?.status.success());
    run(
        root,
        &["conflicts", &job.to_string(), "replace", "--confirm"],
    )?;
    fs::write(&path, b"edited-after-confirmation")?;
    assert!(!output(root, &["start"])?.status.success());
    assert_eq!(fs::read(&path)?, b"edited-after-confirmation");
    assert_eq!(state(root, job)?, "Failed");
    assert_eq!(server.hits("/moving.bin"), 0);
    let listed = conflicts(root)?;
    assert_eq!(listed["conflicts"][0]["decision"], serde_json::Value::Null);
    assert_eq!(listed["conflicts"][0]["size"], 25);
    Ok(())
}

#[test]
fn reuse_needs_a_trusted_identical_file() -> TestResult {
    let (dir, server) = setup()?;
    let root = dir.path();
    assert_eq!(
        run(root, &["policy", "if-exists", "reuse"])?,
        "if-exists reuse\nforced 5"
    );
    let same = add(root, &server, "same.bin", &["--sha256", PAYLOAD_SHA])?;
    fs::write(root.join("out/same.bin"), PAYLOAD)?;
    let other = add(root, &server, "other.bin", &["--sha256", PAYLOAD_SHA])?;
    fs::write(root.join("out/other.bin"), ORIGINAL)?;
    let unknown = add(root, &server, "unknown.bin", &[])?;
    fs::write(root.join("out/unknown.bin"), PAYLOAD)?;
    assert!(!output(root, &["start"])?.status.success());
    assert_eq!(state(root, same)?, "Completed");
    assert_eq!(state(root, other)?, "Failed");
    assert_eq!(state(root, unknown)?, "Failed");
    assert_eq!(
        server.hits("/same.bin") + server.hits("/other.bin") + server.hits("/unknown.bin"),
        0
    );
    assert_eq!(fs::read(root.join("out/other.bin"))?, ORIGINAL);
    let listed = conflicts(root)?;
    let mut details: Vec<&str> = listed["conflicts"]
        .as_array()
        .map_or_else(Vec::new, |rows| {
            rows.iter().filter_map(|r| r["detail"].as_str()).collect()
        });
    details.sort_unstable();
    assert_eq!(
        details,
        ["existing file differs", "no trusted sha256 to verify"]
    );
    assert_ne!(ORIGINAL_SHA, PAYLOAD_SHA);
    Ok(())
}

#[test]
fn auto_rename_follows_the_java_counter_and_skips_taken_names() -> TestResult {
    let (dir, server) = setup()?;
    let root = dir.path();
    run(root, &["policy", "if-exists", "rename"])?;
    let plain = add(root, &server, "a.bin", &[])?;
    let counted = add(root, &server, "b_7.bin", &[])?;
    for name in ["a.bin", "a_2.bin", "b_7.bin"] {
        fs::write(root.join("out").join(name), ORIGINAL)?;
    }
    run(root, &["start"])?;
    assert_eq!(state(root, plain)?, "Completed");
    assert_eq!(state(root, counted)?, "Completed");
    assert_eq!(fs::read(root.join("out/a_3.bin"))?, PAYLOAD);
    assert_eq!(fs::read(root.join("out/b_8.bin"))?, PAYLOAD);
    for name in ["a.bin", "a_2.bin", "b_7.bin"] {
        assert_eq!(fs::read(root.join("out").join(name))?, ORIGINAL);
    }
    Ok(())
}

#[test]
fn symlinked_destinations_are_never_followed() -> TestResult {
    let (dir, server) = setup()?;
    let root = dir.path();
    run(root, &["policy", "if-exists", "rename"])?;
    let job = add(root, &server, "link.bin", &[])?;
    fs::write(root.join("target.bin"), ORIGINAL)?;
    std::os::unix::fs::symlink(root.join("target.bin"), root.join("out/link.bin"))?;
    assert!(!output(root, &["start"])?.status.success());
    assert_eq!(state(root, job)?, "Failed");
    assert_eq!(fs::read(root.join("target.bin"))?, ORIGINAL);
    assert!(
        fs::symlink_metadata(root.join("out/link.bin"))?
            .file_type()
            .is_symlink()
    );
    Ok(())
}

#[test]
fn policy_values_are_validated_and_corrupt_files_stop_runs() -> TestResult {
    let (dir, server) = setup()?;
    let root = dir.path();
    assert_eq!(run(root, &["policy"])?, "if-exists ask\nforced 5");
    for bad in [
        &["policy", "forced", "0"][..],
        &["policy", "forced", "41"],
        &["policy", "if-exists", "replace"],
        &["policy", "if-exists", "overwrite"],
    ] {
        assert!(!output(root, bad)?.status.success(), "{bad:?}");
    }
    assert_eq!(
        run(root, &["policy", "forced", "40"])?,
        "if-exists ask\nforced 40"
    );
    assert_eq!(
        run(root, &["policy", "--json"])?,
        r#"{"if_exists":"ask","max_forced":40,"version":1}"#
    );
    let job = add(root, &server, "x.bin", &[])?;
    fs::write(root.join("state/engine-policy.json"), b"{broken")?;
    let failed = output(root, &["start"])?;
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("engine-policy.json is corrupt"));
    assert_eq!(server.hits("/x.bin"), 0);
    assert_eq!(state(root, job)?, "Queued");
    Ok(())
}

fn saturate(forced: &str, expected: usize) -> TestResult {
    let (dir, server) = setup()?;
    let root = dir.path();
    fs::write(
        root.join("state/desktop-settings.json"),
        r#"{"version":4,"light":false,"jobs":1,"per_host":1,"per_host_enabled":false,"connections":1,"directory":""}"#,
    )?;
    run(root, &["policy", "forced", forced])?;
    let ids: Vec<u64> = (1..=5)
        .map(|n| add(root, &server, &format!("slow{n}.bin"), &[]))
        .collect::<io::Result<_>>()?;
    server.held.store(true, Ordering::SeqCst);
    let mut daemon = daemon(root)?;
    wait(|| Ok((server.active.load(Ordering::SeqCst) == 1).then_some(())))?;
    thread::sleep(Duration::from_millis(1500));
    assert_eq!(server.active.load(Ordering::SeqCst), 1);
    let targets: Vec<String> = ids[2..].iter().map(u64::to_string).collect();
    let mut args = vec!["queue", "force-start"];
    args.extend(targets.iter().map(String::as_str));
    run(root, &args)?;
    wait(|| Ok((server.active.load(Ordering::SeqCst) >= expected).then_some(())))?;
    thread::sleep(Duration::from_millis(1500));
    assert_eq!(server.active.load(Ordering::SeqCst), expected);
    server.held.store(false, Ordering::SeqCst);
    for id in &ids {
        wait(|| Ok((state(root, *id)? == "Completed").then_some(())))?;
    }
    assert_eq!(server.peak.load(Ordering::SeqCst), expected);
    assert_eq!(server.hits("/slow2.bin"), 1);
    stop(root, &mut daemon)?;
    Ok(())
}

#[test]
fn forced_downloads_use_only_the_configured_extra_slots() -> TestResult {
    saturate("2", 3)
}

#[test]
fn forced_downloads_start_beyond_the_normal_limit_and_release_slots() -> TestResult {
    saturate("5", 4)
}
