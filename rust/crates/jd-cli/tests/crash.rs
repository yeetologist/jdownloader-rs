use std::{
    fs,
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;

const MIB: usize = 1024 * 1024;
const IN_FLIGHT: usize = 64 * 1024;
const TOTAL: usize = 2 * MIB + 4;
const SHA256: &str = "7dfcc3dd2e7168b6095e56c52521ac299cdc75e518fa8fa0f216a3f1302d5c27";
const ETAG: &str = "\"fixture-v1\"";
const TIMEOUT: Duration = Duration::from_secs(15);
const OUTPUT: &str = "result.bin";

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn poll<T>(mut check: impl FnMut() -> io::Result<Option<T>>) -> io::Result<T> {
    let start = Instant::now();
    while start.elapsed() < TIMEOUT {
        if let Some(value) = check()? {
            return Ok(value);
        }
        thread::sleep(Duration::from_millis(10));
    }
    Err(io::ErrorKind::TimedOut.into())
}

impl Process {
    fn finish(&mut self) -> io::Result<ExitStatus> {
        poll(|| self.0.try_wait())
    }

    fn kill(mut self) -> io::Result<()> {
        self.0.kill()?;
        assert!(!self.finish()?.success());
        Ok(())
    }

    fn failure(mut self) -> io::Result<()> {
        assert_eq!(self.finish()?.code(), Some(1));
        Ok(())
    }

    fn success(mut self) -> io::Result<()> {
        let status = self.finish()?;
        assert!(status.success(), "CLI exited with {status}");
        Ok(())
    }
}

struct Queue {
    dir: TempDir,
    listener: TcpListener,
    data: Vec<u8>,
}

impl Queue {
    fn new() -> io::Result<Self> {
        Self::with_digest(true)
    }
    fn with_digest(expected: bool) -> io::Result<Self> {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let url = format!("http://{}/file", listener.local_addr()?);
        let mut data = vec![b'a'; MIB];
        data.resize(2 * MIB, b'b');
        data.extend_from_slice(b"tail");
        let queue = Self {
            dir: tempfile::tempdir()?,
            listener,
            data,
        };
        let mut args = vec!["add", &url, "--output", OUTPUT];
        if expected {
            args.extend(["--sha256", SHA256]);
        }
        queue.cli(&args)?.success()?;
        Ok(queue)
    }

    fn output(&self) -> PathBuf {
        self.dir.path().join(OUTPUT)
    }

    fn cli(&self, args: &[&str]) -> io::Result<Process> {
        Command::new(env!("CARGO_BIN_EXE_jd-cli"))
            .current_dir(self.dir.path())
            .args(["--state", "queue"])
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map(Process)
    }

    fn state(&self, expected: &str) -> io::Result<()> {
        let mut list = self.cli(&["list"])?;
        assert!(list.finish()?.success());
        let stdout = list.0.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let text = io::read_to_string(stdout)?;
        assert_eq!(text.split_whitespace().nth(1), Some(expected));
        Ok(())
    }

    fn request(&self) -> io::Result<(TcpStream, String)> {
        let mut stream = poll(|| match self.listener.accept() {
            Ok((stream, _)) => Ok(Some(stream)),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e),
        })?;
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        let mut bytes = Vec::new();
        let mut buf = [0; 1024];
        while !bytes.ends_with(b"\r\n\r\n") {
            let n = stream.read(&mut buf)?;
            if n == 0 || bytes.len() + n > 8192 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            bytes.extend_from_slice(&buf[..n]);
        }
        let headers = String::from_utf8(bytes).map_err(io::Error::other)?;
        assert!(headers.starts_with("GET /file HTTP/1.1\r\n"));
        Ok((stream, headers))
    }

    fn start(&self) -> io::Result<Process> {
        let child = self.cli(&["start"])?;
        let (mut stream, headers) = self.request()?;
        match header(&headers, "range") {
            Some("bytes=0-0") => self.partial(&mut stream, 0, 1)?,
            None => write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {TOTAL}\r\nAccept-Ranges: bytes\r\nETag: {ETAG}\r\nConnection: close\r\n\r\n"
            )?,
            _ => return Err(io::Error::other("expected a metadata request")),
        }
        Ok(child)
    }

    fn range(&self, start: usize) -> io::Result<TcpStream> {
        let (stream, headers) = self.request()?;
        let end = (start + MIB).min(TOTAL) - 1;
        let expected = format!("bytes={start}-{end}");
        assert_eq!(header(&headers, "range"), Some(expected.as_str()));
        assert_eq!(header(&headers, "if-range"), Some(ETAG));
        Ok(stream)
    }

    fn partial(&self, stream: &mut TcpStream, start: usize, len: usize) -> io::Result<()> {
        partial_headers(stream, start, len)?;
        stream.write_all(&self.data[start..start + len])
    }

    fn unavailable(&self) -> io::Result<()> {
        self.range(MIB)?.write_all(
            b"HTTP/1.1 503 Service Unavailable\r\nRetry-After: 0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
    }

    fn serve(&self, start: usize) -> io::Result<()> {
        self.partial(&mut self.range(start)?, start, MIB.min(TOTAL - start))
    }

    fn interruptible(&self) -> io::Result<(Process, TcpStream)> {
        let child = self.start()?;
        self.serve(0)?;
        let mut stream = self.range(MIB)?;
        partial_headers(&mut stream, MIB, MIB)?;
        stream.write_all(&self.data[MIB..MIB + IN_FLIGHT])?;
        let part = fs::File::open(self.dir.path().join("queue/1/range/payload.part"))?;
        poll(|| Ok((part.metadata()?.len() > MIB as u64).then_some(())))?;
        assert!(!self.output().try_exists()?);
        Ok((child, stream))
    }

    fn complete(&self, child: Process) -> io::Result<()> {
        self.serve(MIB)?;
        self.serve(2 * MIB)?;
        child.success()?;
        assert!(fs::read(self.output())?.iter().eq(&self.data));
        self.state("Completed")
    }
}

fn partial_headers(stream: &mut TcpStream, start: usize, len: usize) -> io::Result<()> {
    let end = start + len - 1;
    write!(
        stream,
        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{TOTAL}\r\nContent-Length: {len}\r\nAccept-Ranges: bytes\r\nETag: {ETAG}\r\nConnection: close\r\n\r\n"
    )
}

fn header<'a>(headers: &'a str, name: &str) -> Option<&'a str> {
    headers
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.trim())
}

#[test]
fn killed_mid_range_restarts_at_the_last_durable_boundary() -> io::Result<()> {
    let queue = Queue::new()?;
    let (child, stream) = queue.interruptible()?;
    child.kill()?;
    drop(stream);
    assert!(!queue.output().try_exists()?);
    queue.state("Queued")?;
    queue.complete(queue.start()?)
}

#[test]
fn recovery_rejects_an_unrelated_file_of_the_expected_length() -> io::Result<()> {
    let queue = Queue::new()?;
    let (child, stream) = queue.interruptible()?;
    child.kill()?;
    drop(stream);
    let mut other = queue.data.clone();
    other[TOTAL - 1] ^= 1;
    fs::write(queue.output(), &other)?;
    queue.state("Failed")?;
    queue.cli(&["start"])?.success()?;
    assert!(fs::read(queue.output())?.iter().eq(&other));
    Ok(())
}

#[test]
fn transient_failure_retries_the_same_conditional_range() -> io::Result<()> {
    let queue = Queue::new()?;
    let child = queue.start()?;
    queue.serve(0)?;
    queue.unavailable()?;
    queue.complete(child)
}

#[test]
fn retries_only_the_failed_range_then_resumes_after_exhaustion() -> io::Result<()> {
    let queue = Queue::new()?;
    let child = queue.start()?;
    queue.serve(0)?;
    for _ in 0..3 {
        queue.unavailable()?;
    }
    child.failure()?;
    assert!(!queue.output().try_exists()?);
    queue.state("Failed")?;
    queue.cli(&["resume", "1"])?.success()?;
    queue.complete(queue.start()?)
}

fn stop_running(queue: &Queue, action: &str) -> io::Result<()> {
    let (mut child, mut stream) = queue.interruptible()?;
    queue.cli(&[action, "1"])?.success()?;
    for block in queue.data[MIB + IN_FLIGHT..2 * MIB].chunks(8192) {
        if child.0.try_wait()?.is_some() || stream.write_all(block).is_err() {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    child.success()?;
    assert!(!queue.output().try_exists()?);
    Ok(())
}

#[test]
fn second_process_pauses_running_transfer_and_resume_keeps_prefix() -> io::Result<()> {
    let queue = Queue::new()?;
    stop_running(&queue, "pause")?;
    queue.state("Paused")?;
    queue.cli(&["resume", "1"])?.success()?;
    queue.complete(queue.start()?)
}

#[test]
fn second_process_cancels_running_transfer_permanently() -> io::Result<()> {
    let queue = Queue::new()?;
    stop_running(&queue, "cancel")?;
    queue.state("Cancelled")?;
    queue.cli(&["resume", "1"])?.failure()?;
    queue.cli(&["start"])?.success()?;
    queue.state("Cancelled")?;
    assert!(!queue.output().try_exists()?);
    Ok(())
}

#[test]
fn publication_does_not_replace_a_file_created_during_transfer() -> io::Result<()> {
    let queue = Queue::new()?;
    let child = queue.start()?;
    queue.serve(0)?;
    queue.serve(MIB)?;
    let mut last = queue.range(2 * MIB)?;
    fs::write(queue.output(), b"other writer")?;
    queue.partial(&mut last, 2 * MIB, 4)?;
    child.failure()?;
    queue.state("Failed")?;
    assert_eq!(fs::read(queue.output())?, b"other writer");
    Ok(())
}

#[test]
fn no_expected_digest_reuses_committed_prefix_and_allows_live_controls() -> io::Result<()> {
    let queue = Queue::with_digest(false)?;
    let child = queue.start()?;
    queue.serve(0)?;
    let stream = queue.range(MIB)?;
    let mut status = queue.cli(&["status"])?;
    assert!(status.finish()?.success());
    let snapshot = io::read_to_string(status.0.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?)?;
    assert!(snapshot.contains("1 Running"));
    queue.cli(&["limit", "5MB"])?.success()?;
    queue.cli(&["limit", "1MiB", "--job", "1"])?.success()?;
    queue.cli(&["limit", "0", "--job", "1"])?.success()?;
    child.kill()?;
    drop(stream);
    queue.complete(queue.start()?)
}

#[test]
fn simultaneous_ranges_publish_in_order() -> io::Result<()> {
    let queue = Queue::new()?;
    let child = queue.cli(&["start", "--connections", "2"])?;
    let (mut stream, headers) = queue.request()?;
    assert_eq!(header(&headers, "range"), Some("bytes=0-0"));
    queue.partial(&mut stream, 0, 1)?;
    drop(stream);
    let mut pending = Vec::new();
    for _ in 0..2 {
        let (stream, headers) = queue.request()?;
        assert_eq!(header(&headers, "if-range"), Some(ETAG));
        let start = match header(&headers, "range") {
            Some("bytes=0-1048575") => 0,
            Some("bytes=1048576-2097151") => MIB,
            _ => return Err(io::Error::other("unexpected range")),
        };
        pending.push((start, stream));
    }
    pending.sort_by_key(|(start, _)| std::cmp::Reverse(*start));
    for (start, mut stream) in pending {
        queue.partial(&mut stream, start, MIB)?;
    }
    queue.serve(2 * MIB)?;
    child.success()?;
    assert!(fs::read(queue.output())?.iter().eq(&queue.data));
    queue.state("Completed")
}

fn parallel_start(queue: &Queue) -> io::Result<Process> {
    let child = queue.cli(&["start", "--connections", "2"])?;
    let (mut stream, headers) = queue.request()?;
    assert_eq!(header(&headers, "range"), Some("bytes=0-0"));
    queue.partial(&mut stream, 0, 1)?;
    Ok(child)
}

#[test]
fn killed_parallel_download_reuses_out_of_order_durable_segment() -> io::Result<()> {
    let queue = Queue::new()?;
    let child = parallel_start(&queue)?;
    let mut held = Vec::new();
    for _ in 0..2 {
        let (mut stream, headers) = queue.request()?;
        match header(&headers, "range") {
            Some("bytes=1048576-2097151") => queue.partial(&mut stream, MIB, MIB)?,
            Some("bytes=0-1048575") => held.push(stream),
            _ => return Err(io::Error::other("unexpected initial range")),
        }
    }
    held.push(queue.range(2 * MIB)?);
    poll(|| {
        let output = Command::new(env!("CARGO_BIN_EXE_jd-cli"))
            .current_dir(queue.dir.path())
            .args(["--state", "queue", "status"])
            .output()?;
        Ok(String::from_utf8_lossy(&output.stdout)
            .contains("1048576/")
            .then_some(()))
    })?;
    child.kill()?;
    drop(held);
    assert!(!queue.output().exists());
    let resumed = parallel_start(&queue)?;
    let mut seen = Vec::new();
    for _ in 0..2 {
        let (mut stream, headers) = queue.request()?;
        let start = match header(&headers, "range") {
            Some("bytes=0-1048575") => 0,
            Some("bytes=2097152-2097155") => 2 * MIB,
            _ => return Err(io::Error::other("re-fetched a durable segment")),
        };
        seen.push(start);
        queue.partial(&mut stream, start, MIB.min(TOTAL - start))?;
    }
    assert_ne!(seen[0], seen[1]);
    resumed.success()?;
    assert!(!queue.dir.path().join("queue/1/segments").exists());
    assert!(fs::read(queue.output())?.iter().eq(&queue.data));
    queue.state("Completed")
}
