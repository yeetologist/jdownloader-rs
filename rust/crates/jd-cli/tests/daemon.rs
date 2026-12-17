use std::{
    fs,
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(12);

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
        thread::sleep(Duration::from_millis(40));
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

fn start(dir: &Path) -> io::Result<Process> {
    let daemon = Process(cli(dir, &["daemon"]).spawn()?);
    wait(|| Ok((run(dir, &["daemon-status"])? == "running").then_some(())))?;
    Ok(daemon)
}

fn stop(dir: &Path, daemon: &mut Process) -> io::Result<()> {
    assert_eq!(run(dir, &["daemon-stop"])?, "stopping");
    assert!(wait(|| daemon.0.try_wait())?.success());
    assert_eq!(run(dir, &["daemon-status"])?, "stopped");
    Ok(())
}

fn settled(dir: &Path, state: &str) -> io::Result<()> {
    wait(|| Ok(run(dir, &["status"])?.contains(state).then_some(())))?;
    let lock = fs::OpenOptions::new()
        .write(true)
        .open(dir.join("state/queue.lock"))?;
    wait(|| match lock.try_lock() {
        Ok(()) => Ok(Some(())),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(error)) => Err(error),
    })
}

fn accept(server: &TcpListener) -> io::Result<TcpStream> {
    server.set_nonblocking(true)?;
    let mut stream = wait(|| match server.accept() {
        Ok((stream, _)) => Ok(Some(stream)),
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
        Err(e) => Err(e),
    })?;
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        request.push(byte[0]);
    }
    Ok(stream)
}

fn reply(stream: &mut TcpStream) -> io::Result<()> {
    stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nabc")
}

#[test]
fn exclusive_per_state_without_creating_idle_databases() -> io::Result<()> {
    let first = tempfile::tempdir()?;
    let second = tempfile::tempdir()?;
    let dir = first.path();
    assert_eq!(run(dir, &["daemon-stop"])?, "stopped");
    let mut daemon = start(dir)?;
    let mut other = start(second.path())?;
    let mut duplicate = Process(cli(dir, &["daemon"]).spawn()?);
    assert!(!wait(|| duplicate.0.try_wait())?.success());
    stop(second.path(), &mut other)?;
    stop(dir, &mut daemon)?;
    assert!(!dir.join("state/catalog.db").exists());
    assert!(!dir.join("state/packages.db").exists());
    stop(dir, &mut start(dir)?)
}

#[test]
fn picks_up_new_jobs_after_failure_and_drains_before_stopping() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let server = TcpListener::bind("127.0.0.1:0")?;
    let url = format!("http://{}/file", server.local_addr()?);
    run(dir, &["add", &url, "--output", "bad.bin"])?;
    let mut daemon = start(dir)?;
    accept(&server)?.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")?;
    settled(dir, "1 Failed")?;
    run(dir, &["add", &url, "--output", "good.bin"])?;
    let mut stream = accept(&server)?;
    assert_eq!(run(dir, &["daemon-stop"])?, "stopping");
    assert_eq!(run(dir, &["daemon-status"])?, "stopping");
    assert!(daemon.0.try_wait()?.is_none());
    reply(&mut stream)?;
    assert!(wait(|| daemon.0.try_wait())?.success());
    assert_eq!(fs::read(dir.join("good.bin"))?, b"abc");
    assert!(run(dir, &["list"])?.contains("2 Completed"));
    Ok(())
}

#[test]
fn pause_resume_and_cancel_during_transfer() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let server = TcpListener::bind("127.0.0.1:0")?;
    let url = format!("http://{}/file.bin", server.local_addr()?);
    let mut daemon = start(dir)?;
    run(dir, &["add", &url])?;
    for (verb, state) in [("pause", "Paused"), ("cancel", "Cancelled")] {
        let mut stream = accept(&server)?;
        run(dir, &[verb, "1"])?;
        thread::sleep(Duration::from_millis(150));
        let _ = reply(&mut stream);
        drop(stream);
        settled(dir, state)?;
        if verb == "pause" {
            run(dir, &["resume", "1"])?;
        }
    }
    stop(dir, &mut daemon)?;
    assert!(run(dir, &["list"])?.contains("1 Cancelled"));
    assert!(!dir.join("file.bin").exists());
    Ok(())
}
