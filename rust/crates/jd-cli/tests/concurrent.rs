use std::{
    fs,
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::{Child, Command, Output, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(30);
const SIZE: usize = 64 * 1024;

fn cli(dir: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_jd-cli"));
    command
        .current_dir(dir)
        .args(["--state", "state"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn run(dir: &Path, args: &[&str], input: Option<&str>) -> io::Result<Output> {
    let mut child = cli(dir, args).spawn()?;
    if let Some(text) = input {
        child
            .stdin
            .take()
            .ok_or(io::ErrorKind::BrokenPipe)?
            .write_all(text.as_bytes())?;
    }
    drop(child.stdin.take());
    child.wait_with_output()
}

fn ok(dir: &Path, args: &[&str], input: Option<&str>) -> io::Result<String> {
    let output = run(dir, args, input)?;
    assert!(
        output.status.success(),
        "{args:?}: {} {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn wait(mut check: impl FnMut() -> io::Result<bool>) -> io::Result<()> {
    let deadline = Instant::now() + TIMEOUT;
    while Instant::now() < deadline {
        if check()? {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(50));
    }
    Err(io::ErrorKind::TimedOut.into())
}

struct Server {
    url: String,
    release: Arc<AtomicBool>,
}

fn serve(stream: &mut TcpStream, release: &AtomicBool) -> io::Result<()> {
    stream.set_read_timeout(Some(TIMEOUT))?;
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        request.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&request);
    let slow = head.starts_with("GET /slow");
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Length: {SIZE}\r\nConnection: close\r\n\r\n"
    )?;
    for chunk in vec![b'x'; SIZE].chunks(4096) {
        stream.write_all(chunk)?;
        if slow && !release.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(150));
        }
    }
    Ok(())
}

impl Server {
    fn start() -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let url = format!("http://{}", listener.local_addr()?);
        let release = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&release);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let flag = Arc::clone(&flag);
                thread::spawn(move || {
                    let mut stream = stream;
                    let _ = serve(&mut stream, &flag);
                });
            }
        });
        Ok(Self { url, release })
    }
}

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn queue_edits_and_collection_continue_during_an_active_run() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let server = Server::start()?;
    let slow = format!("{}/slow/first.bin", server.url);
    ok(dir, &["add", &slow, "--output", "first.bin"], None)?;
    let mut start = Process(cli(dir, &["start", "--jobs", "2"]).spawn()?);
    wait(|| Ok(ok(dir, &["status"], None)?.contains("1 Running")))?;
    let pasted = format!(
        "see {0}/fast/a.bin\n{0}/fast/b.bin\n{0}/fast/b.bin\n",
        server.url
    );
    ok(dir, &["grab", "-"], Some(&pasted))?;
    let links = ok(dir, &["links"], None)?;
    assert_eq!(links.lines().count(), 2, "{links}");
    let added = ok(
        dir,
        &[
            "add",
            &format!("{}/fast/c.bin", server.url),
            "--output",
            "c.bin",
        ],
        None,
    )?;
    assert!(added.starts_with("2 Queued"), "{added}");
    ok(dir, &["add-links", "all"], None)?;
    ok(dir, &["pause", "2"], None)?;
    let listed = ok(dir, &["list"], None)?;
    assert!(listed.contains("1 Running"), "{listed}");
    assert!(listed.contains("2 Paused"), "{listed}");
    wait(|| {
        let listed = ok(dir, &["list"], None)?;
        Ok(listed.contains("3 Completed") && listed.contains("4 Completed"))
    })?;
    let listed = ok(dir, &["list"], None)?;
    assert!(listed.contains("1 Running"), "{listed}");
    let busy = run(dir, &["start"], None)?;
    assert_eq!(busy.status.code(), Some(1));
    server.release.store(true, Ordering::Relaxed);
    wait(|| Ok(start.0.try_wait()?.is_some()))?;
    let listed = ok(dir, &["list"], None)?;
    assert!(listed.contains("1 Completed"), "{listed}");
    assert!(listed.contains("2 Paused"), "{listed}");
    assert_eq!(fs::read(dir.join("first.bin"))?.len(), SIZE);
    assert_eq!(fs::read(dir.join("a.bin"))?.len(), SIZE);
    assert_eq!(fs::read(dir.join("b.bin"))?.len(), SIZE);
    assert!(!dir.join("c.bin").exists());
    Ok(())
}
