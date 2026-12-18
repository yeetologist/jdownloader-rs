use std::{
    collections::HashMap,
    fs,
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::{Child, Command, Output, Stdio},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(20);
const PAYLOAD: &[u8] = b"engine-waits-synthetic-payload";

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[derive(Clone, Default)]
struct Server {
    replies: Arc<Mutex<HashMap<String, &'static str>>>,
    hits: Arc<Mutex<HashMap<String, usize>>>,
    stop: Arc<AtomicBool>,
    port: u16,
}

impl Server {
    fn start() -> io::Result<Self> {
        Self::on(0)
    }

    fn on(port: u16) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port))?;
        listener.set_nonblocking(true)?;
        let server = Self {
            port: listener.local_addr()?.port(),
            ..Self::default()
        };
        let shared = server.clone();
        thread::spawn(move || {
            while !shared.stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = shared.reply(stream);
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Ok(server)
    }

    fn set(&self, path: &str, head: &'static str) {
        self.replies
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(path.to_owned(), head);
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
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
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
        let head = self
            .replies
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&path)
            .copied()
            .unwrap_or("200 OK");
        if head.starts_with("200") {
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                PAYLOAD.len()
            );
            stream.write_all(header.as_bytes())?;
            stream.write_all(PAYLOAD)?;
        } else {
            let header =
                format!("HTTP/1.1 {head}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            stream.write_all(header.as_bytes())?;
        }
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

fn add(dir: &Path, server: &Server, name: &str) -> io::Result<u64> {
    let out = dir.join("out").join(name);
    let text = run(
        dir,
        &[
            "add",
            &server.url(&format!("/{name}")),
            "--output",
            &out.to_string_lossy(),
        ],
    )?;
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

fn waits(dir: &Path) -> io::Result<serde_json::Value> {
    serde_json::from_str(&run(dir, &["waits", "--json"])?).map_err(io::Error::other)
}

fn setup() -> io::Result<(tempfile::TempDir, Server)> {
    let dir = tempfile::tempdir()?;
    fs::create_dir_all(dir.path().join("state"))?;
    fs::create_dir_all(dir.path().join("out"))?;
    Ok((dir, Server::start()?))
}

#[test]
fn daemon_defers_file_waits_without_holding_slots_across_restart() -> TestResult {
    let (dir, server) = setup()?;
    let root = dir.path();
    server.set("/busy.bin", "503 Service Unavailable\r\nRetry-After: 0");
    let busy = add(root, &server, "busy.bin")?;
    let ok = add(root, &server, "ok.bin")?;
    let mut first = daemon(root)?;
    wait(|| Ok(root.join("out/ok.bin").is_file().then_some(())))?;
    wait(|| {
        Ok(
            (state(root, busy)? == "Queued" && root.join("state/waits.json").is_file())
                .then_some(()),
        )
    })?;
    assert_eq!(state(root, ok)?, "Completed");
    let listed = waits(root)?;
    let entry = &listed["waits"][0];
    assert_eq!(entry["scope"], "job");
    assert_eq!(entry["target"], busy);
    assert_eq!(entry["cause"], "file-unavailable");
    assert!(
        entry["remaining_secs"]
            .as_u64()
            .is_some_and(|s| (880..=900).contains(&s))
    );
    let requests = server.hits("/busy.bin");
    stop(root, &mut first)?;
    let mut second = daemon(root)?;
    thread::sleep(Duration::from_millis(2500));
    assert_eq!(server.hits("/busy.bin"), requests);
    assert_eq!(state(root, busy)?, "Queued");
    assert_eq!(waits(root)?["waits"][0]["cause"], "file-unavailable");
    server.set("/busy.bin", "200 OK");
    assert_eq!(
        run(root, &["resume", &busy.to_string()])?,
        format!("{busy} Queued")
    );
    wait(|| Ok(root.join("out/busy.bin").is_file().then_some(())))?;
    assert_eq!(fs::read(root.join("out/busy.bin"))?, PAYLOAD);
    wait(|| Ok((state(root, busy)? == "Completed").then_some(())))?;
    assert_eq!(waits(root)?["waits"], serde_json::json!([]));
    stop(root, &mut second)?;
    Ok(())
}

#[test]
fn host_cooldown_blocks_same_host_and_honours_longer_retry_after() -> TestResult {
    let (dir, server) = setup()?;
    let root = dir.path();
    server.set("/limited.bin", "429 Too Many Requests\r\nRetry-After: 3600");
    let limited = add(root, &server, "limited.bin")?;
    let start = run(root, &["start", "--defer", "--jobs", "1"])?;
    assert!(start.contains(&format!("{limited} Queued")), "{start}");
    let entry = waits(root)?["waits"][0].clone();
    assert_eq!(
        (entry["scope"].as_str(), entry["cause"].as_str()),
        (Some("host"), Some("host-unavailable"))
    );
    assert_eq!(entry["target"], "127.0.0.1");
    assert!(entry["remaining_secs"].as_u64().is_some_and(|s| s > 3500));
    let other = add(root, &server, "other.bin")?;
    let held = run(root, &["start"])?;
    assert!(
        held.contains(&format!("{other} Waiting host-unavailable")),
        "{held}"
    );
    assert!(
        held.contains(&format!("{limited} Waiting host-unavailable")),
        "{held}"
    );
    assert_eq!(server.hits("/other.bin"), 0);
    assert_eq!(run(root, &["waits", "clear", "--host", "127.0.0.1"])?, "1");
    server.set("/limited.bin", "200 OK");
    let done = run(root, &["start"])?;
    assert!(done.contains(&format!("{other} Completed")), "{done}");
    assert!(done.contains(&format!("{limited} Completed")), "{done}");
    Ok(())
}

#[test]
fn server_deadlines_beyond_a_day_are_kept_across_runs() -> TestResult {
    let (dir, server) = setup()?;
    let root = dir.path();
    server.set(
        "/later.bin",
        "503 Service Unavailable\r\nRetry-After: 172800",
    );
    let later = add(root, &server, "later.bin")?;
    let start = run(root, &["start", "--defer"])?;
    assert!(start.contains(&format!("{later} Queued")), "{start}");
    let entry = waits(root)?["waits"][0].clone();
    assert_eq!(entry["cause"], "file-unavailable");
    assert!(
        entry["remaining_secs"]
            .as_u64()
            .is_some_and(|s| (172_700..=172_800).contains(&s)),
        "{entry}"
    );
    let held = run(root, &["start", "--defer"])?;
    assert!(
        held.contains(&format!("{later} Waiting file-unavailable")),
        "{held}"
    );
    assert_eq!(server.hits("/later.bin"), 1);
    Ok(())
}

#[test]
fn one_shot_start_keeps_terminal_failures_and_never_creates_waits() -> TestResult {
    let (dir, server) = setup()?;
    let root = dir.path();
    server.set("/busy.bin", "503 Service Unavailable\r\nRetry-After: 0");
    let busy = add(root, &server, "busy.bin")?;
    let out = output(root, &["start"])?;
    assert!(!out.status.success());
    assert_eq!(state(root, busy)?, "Failed");
    assert!(!root.join("state/waits.json").exists());
    assert_eq!(run(root, &["waits"])?, "");
    Ok(())
}

#[test]
fn terminal_and_corrupt_wait_state_is_reported() -> TestResult {
    let (dir, server) = setup()?;
    let root = dir.path();
    server.set("/gone.bin", "404 Not Found");
    let gone = add(root, &server, "gone.bin")?;
    assert!(!output(root, &["start", "--defer"])?.status.success());
    assert_eq!(state(root, gone)?, "Failed");
    assert!(!root.join("state/waits.json").exists());
    let queued = add(root, &server, "later.bin")?;
    fs::write(root.join("state/waits.json"), "{")?;
    let out = output(root, &["start", "--defer"])?;
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("corrupt"));
    assert_eq!(state(root, queued)?, "Queued");
    assert_eq!(server.hits("/later.bin"), 0);
    Ok(())
}

#[test]
fn daemon_waits_for_connectivity_then_wakes_itself() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir_all(root.join("state"))?;
    let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
    let url = format!("http://127.0.0.1:{port}/late.bin");
    let out = root.join("late.bin");
    run(root, &["add", &url, "--output", &out.to_string_lossy()])?;
    let mut worker = daemon(root)?;
    wait(|| Ok(root.join("state/waits.json").is_file().then_some(())))?;
    let entry = waits(root)?["waits"][0].clone();
    assert_eq!(entry["cause"], "connection");
    assert!(entry["remaining_secs"].as_u64().is_some_and(|s| s <= 15));
    let server = Server::on(port)?;
    let deadline = Instant::now() + Duration::from_secs(40);
    while !out.is_file() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(fs::read(&out)?, PAYLOAD);
    assert_eq!(server.hits("/late.bin"), 1);
    stop(root, &mut worker)?;
    Ok(())
}
