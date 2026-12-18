use jd_download::{
    checkpoint::JobId,
    live_queue::{LiveQueueStore, Priority, StopMark},
};
use std::{
    fs,
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(20);
const PAYLOAD: &[u8] = b"live-activation-payload";

type TestResult = Result<(), Box<dyn std::error::Error>>;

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

struct Server {
    port: u16,
    order: Arc<Mutex<Vec<String>>>,
    gate: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.gate.store(true, Ordering::Relaxed);
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Server {
    fn start() -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let server = Self {
            port,
            order: Arc::default(),
            gate: Arc::default(),
            stop: Arc::default(),
        };
        let (order, gate, stop) = (
            Arc::clone(&server.order),
            Arc::clone(&server.gate),
            Arc::clone(&server.stop),
        );
        thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let (order, gate) = (Arc::clone(&order), Arc::clone(&gate));
                        thread::spawn(move || handle(stream, &order, &gate));
                    }
                    Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });
        Ok(server)
    }

    fn url(&self, name: &str) -> String {
        format!("http://127.0.0.1:{}/{name}", self.port)
    }

    fn first_requests(&self) -> Vec<String> {
        let mut seen = Vec::new();
        for path in self
            .order
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
        {
            if !seen.contains(path) {
                seen.push(path.clone());
            }
        }
        seen
    }
}

fn handle(mut stream: TcpStream, order: &Mutex<Vec<String>>, gate: &AtomicBool) {
    let _ = stream.set_nonblocking(false);
    let mut buf = [0u8; 2048];
    let Ok(n) = stream.read(&mut buf) else {
        return;
    };
    let req = String::from_utf8_lossy(&buf[..n]).into_owned();
    let path = req.split_whitespace().nth(1).unwrap_or("").to_owned();
    order
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(path.clone());
    if path.starts_with("/slow") {
        while !gate.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(20));
        }
    }
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        PAYLOAD.len()
    );
    let _ = stream.write_all(head.as_bytes());
    if !req.starts_with("HEAD ") {
        let _ = stream.write_all(PAYLOAD);
    }
    let _ = stream.flush();
}

fn add(dir: &Path, server: &Server, name: &str) -> io::Result<u64> {
    let out = dir.join("out").join(name);
    let out = out.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    let line = run(dir, &["add", &server.url(name), "--output", out])?;
    line.split_whitespace()
        .next()
        .and_then(|id| id.parse().ok())
        .ok_or_else(|| io::ErrorKind::InvalidData.into())
}

fn setup() -> io::Result<(tempfile::TempDir, Server)> {
    let dir = tempfile::tempdir()?;
    fs::create_dir_all(dir.path().join("state"))?;
    fs::create_dir_all(dir.path().join("out"))?;
    Ok((dir, Server::start()?))
}

fn done(dir: &Path, name: &str) -> bool {
    fs::read(dir.join("out").join(name)).is_ok_and(|bytes| bytes == PAYLOAD)
}

#[tokio::test]
async fn start_follows_live_priority_order_and_skips_disabled_jobs() -> TestResult {
    let (dir, server) = setup()?;
    let root = dir.path();
    let first = add(root, &server, "a.bin")?;
    let second = add(root, &server, "b.bin")?;
    let third = add(root, &server, "c.bin")?;
    let fourth = add(root, &server, "d.bin")?;
    {
        let store = LiveQueueStore::open(&root.join("state/live_queue.db")).await?;
        for (id, priority) in [
            (first, Priority::Default),
            (second, Priority::Default),
            (third, Priority::Highest),
            (fourth, Priority::Low),
        ] {
            store.ensure_job(JobId(id), "pkg", priority).await?;
        }
        store.set_job_enabled(&[JobId(second)], false).await?;
    }
    run(root, &["start", "--jobs", "1"])?;
    assert_eq!(server.first_requests(), ["/c.bin", "/a.bin", "/d.bin"]);
    assert!(!done(root, "b.bin"));
    let list = run(root, &["list"])?;
    assert!(list.contains(&format!("{second} Queued")), "{list}");
    Ok(())
}

#[tokio::test]
async fn reached_stop_mark_holds_remaining_jobs_until_a_new_session() -> TestResult {
    let (dir, server) = setup()?;
    let root = dir.path();
    let first = add(root, &server, "a.bin")?;
    let second = add(root, &server, "b.bin")?;
    let third = add(root, &server, "c.bin")?;
    LiveQueueStore::open(&root.join("state/live_queue.db"))
        .await?
        .set_stop_mark(&StopMark::Job(JobId(second)))
        .await?;
    run(root, &["start", "--jobs", "1"])?;
    assert!(done(root, "a.bin") && done(root, "b.bin"));
    assert!(!done(root, "c.bin"));
    let list = run(root, &["list"])?;
    assert!(list.contains(&format!("{third} Queued")), "{list}");
    assert!(list.contains(&format!("{first} Completed")), "{list}");
    run(root, &["start", "--jobs", "1"])?;
    assert!(done(root, "c.bin"));
    let mark = LiveQueueStore::open(&root.join("state/live_queue.db"))
        .await?
        .stop_mark()
        .await?;
    assert_eq!(mark, StopMark::None);
    Ok(())
}

#[test]
fn daemon_applies_graceful_stop_and_stop_marks_during_an_active_batch() -> TestResult {
    let (dir, server) = setup()?;
    let root = dir.path();
    fs::write(
        root.join("state/desktop-settings.json"),
        r#"{"version":4,"light":false,"jobs":1,"per_host":1,"connections":1,"directory":""}"#,
    )?;
    add(root, &server, "slow-a.bin")?;
    add(root, &server, "b.bin")?;
    let third = add(root, &server, "c.bin")?;
    let daemon = Process(cli(root, &["daemon"]).spawn()?);
    wait(|| Ok((server.first_requests().len() == 1).then_some(())))?;
    assert_eq!(server.first_requests(), ["/slow-a.bin"]);
    run(root, &["queue", "stop-graceful"])?;
    thread::sleep(Duration::from_millis(1500));
    server.gate.store(true, Ordering::Relaxed);
    wait(|| Ok(done(root, "slow-a.bin").then_some(())))?;
    thread::sleep(Duration::from_millis(2500));
    assert_eq!(server.first_requests(), ["/slow-a.bin"]);
    assert!(!done(root, "b.bin"));
    run(root, &["queue", "stop-mark", "job", &third.to_string()])?;
    run(root, &["queue", "start"])?;
    wait(|| Ok((done(root, "b.bin") && done(root, "c.bin")).then_some(())))?;
    assert_eq!(server.first_requests(), ["/slow-a.bin", "/b.bin", "/c.bin"]);
    assert_eq!(run(root, &["daemon-stop"])?, "stopping");
    let mut daemon = daemon;
    assert!(wait(|| daemon.0.try_wait())?.success());
    Ok(())
}

#[test]
fn daemon_applies_priority_to_ordinary_jobs_while_a_transfer_runs() -> TestResult {
    let (dir, server) = setup()?;
    let root = dir.path();
    fs::write(
        root.join("state/desktop-settings.json"),
        r#"{"version":4,"light":false,"jobs":1,"per_host":1,"connections":1,"directory":""}"#,
    )?;
    add(root, &server, "slow-a.bin")?;
    add(root, &server, "b.bin")?;
    let third = add(root, &server, "c.bin")?;
    let daemon = Process(cli(root, &["daemon"]).spawn()?);
    wait(|| Ok((server.first_requests().len() == 1).then_some(())))?;
    run(root, &["queue", "priority", &third.to_string(), "3"])?;
    thread::sleep(Duration::from_millis(2500));
    server.gate.store(true, Ordering::Relaxed);
    wait(|| Ok((done(root, "b.bin") && done(root, "c.bin")).then_some(())))?;
    assert_eq!(server.first_requests(), ["/slow-a.bin", "/c.bin", "/b.bin"]);
    assert_eq!(run(root, &["daemon-stop"])?, "stopping");
    let mut daemon = daemon;
    assert!(wait(|| daemon.0.try_wait())?.success());
    Ok(())
}
