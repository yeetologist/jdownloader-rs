//! Combined application regression: link grabber rules, live queue edits,
//! daemon downloads, interruption, recovery, verification and history.
use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::Path,
    process::{Child, Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(30);

struct Daemon(Child);

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn cli(root: &Path) -> Command {
    let mut cli = Command::new(env!("CARGO_BIN_EXE_jd-cli"));
    cli.current_dir(root)
        .args(["--state", "state"])
        .stdin(Stdio::null());
    cli
}

fn run(root: &Path, args: &[&str]) -> io::Result<String> {
    let Output {
        status,
        stdout,
        stderr,
    } = cli(root).args(args).output()?;
    assert!(
        status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&stderr)
    );
    String::from_utf8(stdout).map_err(io::Error::other)
}

fn wait_until(mut check: impl FnMut() -> io::Result<bool>, what: &str) -> io::Result<()> {
    let deadline = Instant::now() + TIMEOUT;
    while !check()? {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

fn request(server: &TcpListener) -> io::Result<(String, TcpStream)> {
    let deadline = Instant::now() + TIMEOUT;
    let socket = loop {
        match server.accept() {
            Ok((socket, _)) => break socket,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(e),
        }
    };
    socket.set_nonblocking(false)?;
    socket.set_read_timeout(Some(TIMEOUT))?;
    let mut lines = BufReader::new(&socket).lines();
    let first = lines.next().transpose()?.unwrap_or_default();
    let path = first
        .split_whitespace()
        .nth(1)
        .unwrap_or_default()
        .to_owned();
    for line in lines {
        if line?.is_empty() {
            let mut socket = socket;
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\n"
            )?;
            return Ok((path, socket));
        }
    }
    Err(io::ErrorKind::UnexpectedEof.into())
}

fn job_state(root: &Path, id: u64) -> io::Result<String> {
    Ok(run(root, &["status"])?
        .lines()
        .find(|line| line.starts_with(&format!("{id} ")))
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or_default()
        .to_owned())
}

#[test]
fn collection_live_edit_download_interruption_recovery_and_history() -> io::Result<()> {
    let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    server.set_nonblocking(true)?;
    let base = format!("http://{}/files/", server.local_addr()?);
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir_all(root.join("state"))?;
    fs::write(
        root.join("state/desktop-settings.json"),
        r#"{"version":4,"light":false,"jobs":1,"per_host":1,"connections":1,"directory":""}"#,
    )?;
    fs::write(
        root.join("state/collection-rules.json"),
        r#"{"schema_version":1,"rules":[
            {"id":"d","name":"No samples","kind":"deny_filter","enabled":true,"op":"contains",
             "pattern":"sample","package_name":"","folder":"","rename":"","priority":0},
            {"id":"p","name":"Important first","kind":"packagizer","enabled":true,"op":"contains",
             "pattern":"important","package_name":"","folder":"","rename":"","priority":2}]}"#,
    )?;
    fs::write(
        root.join("index.html"),
        r#"<a href="plain">a</a><a href="important">b</a><a href="sample">c</a>"#,
    )?;

    // Collection: the deny filter keeps the sample out of the LinkGrabber.
    let collected = run(root, &["grab", "index.html", "--base", &base])?;
    assert!(collected.contains("Collected 2 new links"), "{collected}");
    assert!(run(root, &["filtered"])?.contains("/files/sample No samples"));
    run(root, &["add-links", "all"])?;
    let list = run(root, &["list"])?;
    assert!(
        list.contains("1 Queued") && list.contains("2 Queued"),
        "{list}"
    );

    // Download: the Packagizer priority starts "important" first.
    let daemon = Daemon(cli(root).arg("daemon").stdout(Stdio::null()).spawn()?);
    let (path, mut socket) = request(&server)?;
    assert_eq!(path, "/files/important");
    socket.write_all(b"x")?;
    wait_until(|| Ok(job_state(root, 2)? == "Running"), "important to run")?;

    // Interruption: kill the daemon mid-transfer, then edit the live queue.
    drop(daemon);
    drop(socket);
    run(root, &["queue", "priority", "1", "3"])?;
    assert!(!root.join("important").try_exists()?);

    // Recovery: the restarted daemon reconciles the interrupted job and the
    // live edit now puts "plain" first.
    let daemon = Daemon(cli(root).arg("daemon").stdout(Stdio::null()).spawn()?);
    let (path, mut socket) = request(&server)?;
    assert_eq!(path, "/files/plain");
    socket.write_all(b"full")?;
    drop(socket);
    let (path, mut socket) = request(&server)?;
    assert_eq!(path, "/files/important");
    socket.write_all(b"done")?;
    drop(socket);
    wait_until(
        || Ok(root.join("plain").is_file() && root.join("important").is_file()),
        "both files to publish",
    )?;
    assert_eq!(run(root, &["daemon-stop"])?.trim(), "stopping");
    let mut daemon = daemon;
    wait_until(|| Ok(daemon.0.try_wait()?.is_some()), "daemon to stop")?;
    let list = run(root, &["list"])?;
    assert!(
        list.contains("1 Completed") && list.contains("2 Completed"),
        "{list}"
    );

    // Verification and history.
    assert_eq!(fs::read(root.join("plain"))?, b"full");
    assert_eq!(fs::read(root.join("important"))?, b"done");
    assert!(!root.join("sample").try_exists()?);
    let history = run(root, &["history"])?;
    assert_eq!(
        history.lines().filter(|l| l.contains("Completed")).count(),
        2,
        "{history}"
    );
    Ok(())
}
