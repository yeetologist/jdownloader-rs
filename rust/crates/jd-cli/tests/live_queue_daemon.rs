use jd_download::live_queue::{
    DEFAULT_PAUSE_SPEED, LimitsPatch, LiveQueueStore, Priority, QueueCommand, StopMarkInput,
};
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

const TIMEOUT: Duration = Duration::from_secs(15);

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

fn start_daemon(dir: &Path) -> io::Result<Process> {
    let daemon = Process(cli(dir, &["daemon"]).spawn()?);
    wait(|| Ok((run(dir, &["daemon-status"])? == "running").then_some(())))?;
    Ok(daemon)
}

fn stop_daemon(dir: &Path, daemon: &mut Process) -> io::Result<()> {
    assert_eq!(run(dir, &["daemon-stop"])?, "stopping");
    assert!(wait(|| daemon.0.try_wait())?.success());
    assert_eq!(run(dir, &["daemon-status"])?, "stopped");
    Ok(())
}

fn serve_file(payload: &'static [u8]) -> io::Result<(u16, Arc<AtomicBool>)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    listener.set_nonblocking(true)?;
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    thread::spawn(move || {
        while !flag.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = handle(&mut stream, payload);
                }
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });
    Ok((port, stop))
}

fn handle(stream: &mut TcpStream, payload: &[u8]) -> io::Result<()> {
    let mut buf = [0u8; 2048];
    let n = stream.read(&mut buf)?;
    let req = String::from_utf8_lossy(&buf[..n]);
    let head = req.starts_with("HEAD ");
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    stream.write_all(response.as_bytes())?;
    if !head {
        stream.write_all(payload)?;
    }
    stream.flush()
}

#[tokio::test]
async fn daemon_processes_live_commands_pause_stop_mark_and_restart() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let state = root.join("state");
    let out_dir = root.join("out");
    fs::create_dir_all(&state)?;
    fs::create_dir_all(&out_dir)?;

    let payload = b"hello-live-queue-daemon-payload";
    let (port, server_stop) = serve_file(payload)?;

    let mut daemon = start_daemon(root)?;
    let db = state.join("live_queue.db");

    LiveQueueStore::open(&db)
        .await?
        .enqueue_command(&QueueCommand::SetLimits {
            patch: LimitsPatch {
                bandwidth: Some(200_000),
                bandwidth_enabled: Some(true),
                pause_speed: None,
                max_jobs: None,
                max_per_host: None,
                max_connections: None,
            },
        })
        .await?;
    LiveQueueStore::open(&db)
        .await?
        .enqueue_command(&QueueCommand::GlobalPause)
        .await?;

    let bw_path = state.join("bandwidth");
    wait(|| {
        if !bw_path.is_file() {
            return Ok(None);
        }
        let val = fs::read_to_string(&bw_path)?.trim().to_owned();
        Ok((val == DEFAULT_PAUSE_SPEED.to_string()).then_some(()))
    })?;

    LiveQueueStore::open(&db)
        .await?
        .enqueue_command(&QueueCommand::GlobalResume)
        .await?;
    wait(|| {
        let val = fs::read_to_string(&bw_path)?.trim().to_owned();
        Ok((val == "200000").then_some(()))
    })?;

    let first_out = out_dir.join("first.bin");
    LiveQueueStore::open(&db)
        .await?
        .enqueue_command(&QueueCommand::AddLiveJob {
            url: format!("http://127.0.0.1:{port}/first.bin"),
            output: first_out.clone(),
            package: "live".to_owned(),
            priority: Priority::High,
        })
        .await?;

    wait(|| Ok(first_out.is_file().then_some(())))?;
    assert_eq!(fs::read(&first_out)?, payload);

    LiveQueueStore::open(&db)
        .await?
        .enqueue_command(&QueueCommand::SetStopMark {
            input: StopMarkInput::Random,
        })
        .await?;
    stop_daemon(root, &mut daemon)?;

    let second_out = out_dir.join("second.bin");
    LiveQueueStore::open(&db)
        .await?
        .enqueue_command(&QueueCommand::AddLiveJob {
            url: format!("http://127.0.0.1:{port}/second.bin"),
            output: second_out.clone(),
            package: "live".to_owned(),
            priority: Priority::Default,
        })
        .await?;
    LiveQueueStore::open(&db)
        .await?
        .enqueue_command(&QueueCommand::SetStopMark {
            input: StopMarkInput::None,
        })
        .await?;

    let mut restarted = start_daemon(root)?;
    wait(|| Ok(second_out.is_file().then_some(())))?;
    assert_eq!(fs::read(&second_out)?, payload);
    stop_daemon(root, &mut restarted)?;
    server_stop.store(true, Ordering::Relaxed);
    Ok(())
}
