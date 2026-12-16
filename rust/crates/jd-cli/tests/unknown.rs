use jd_download::{monitor, reconcile};
use jd_form::cancel::CancelToken;
use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;

const TIMEOUT: Duration = Duration::from_secs(10);
const SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
const CHUNKED: &str = "Transfer-Encoding: chunked\r\n";

fn cli(root: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_jd-cli"));
    command
        .current_dir(root)
        .args(["--state", "queue"])
        .args(args);
    command
}

fn poll<T>(mut check: impl FnMut() -> io::Result<Option<T>>) -> io::Result<T> {
    let started = Instant::now();
    while started.elapsed() < TIMEOUT {
        if let Some(value) = check()? {
            return Ok(value);
        }
        thread::sleep(Duration::from_millis(10));
    }
    Err(io::ErrorKind::TimedOut.into())
}

struct Transfer {
    root: TempDir,
    child: Child,
}

impl Drop for Transfer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Transfer {
    fn start(headers: &str, verify: bool) -> io::Result<(Self, TcpStream)> {
        let root = tempfile::tempdir()?;
        fs::create_dir(root.path().join("out"))?;
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let url = format!("http://{}/file", listener.local_addr()?);
        let mut add = cli(root.path(), &["add", &url, "--output", "out/file"]);
        if verify {
            add.args(["--sha256", SHA256]);
        }
        assert!(add.output()?.status.success());
        let child = cli(root.path(), &["start"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let transfer = Self { root, child };
        let mut stream = poll(|| match listener.accept() {
            Ok((stream, _)) => Ok(Some(stream)),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e),
        })?;
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        let mut request = BufReader::new(&stream).lines();
        assert_eq!(
            request.next().transpose()?.as_deref(),
            Some("GET /file HTTP/1.1")
        );
        for line in request {
            if line?.is_empty() {
                break;
            }
        }
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nConnection: close\r\n{headers}\r\n"
        )?;
        Ok((transfer, stream))
    }

    fn in_progress(&self) -> io::Result<()> {
        let queue = self.root.path().join("queue");
        poll(|| {
            let status = monitor::status(&queue)?;
            let received = status
                .split_whitespace()
                .nth(2)
                .and_then(|field| field.strip_suffix("/--"))
                .and_then(|bytes| bytes.parse::<u64>().ok());
            Ok(received.filter(|bytes| *bytes > 0))
        })?;
        assert!(!self.root.path().join("out/file").try_exists()?);
        assert!(!queue.join("1/completion.proof").try_exists()?);
        Ok(())
    }

    fn finish(mut self, state: &str) -> io::Result<()> {
        let status = poll(|| self.child.try_wait())?;
        assert_eq!(status.success(), state != "Failed");
        let root = self.root.path();
        let list = cli(root, &["list"]).output()?;
        assert!(list.status.success());
        assert_eq!(
            String::from_utf8_lossy(&list.stdout)
                .split_whitespace()
                .nth(1),
            Some(state)
        );
        let entries = fs::read_dir(root.join("out"))?.count();
        if state == "Completed" {
            assert_eq!(entries, 1);
            let output = root.join("out/file");
            assert_eq!(fs::read(&output)?, b"abc");
            assert!(
                reconcile::inspect(
                    &root.join("queue/1"),
                    &output,
                    None,
                    &CancelToken::default()
                )
                .map_err(io::Error::other)?
            );
            assert!(monitor::status(&root.join("queue"))?.contains("Completed 3/3 bytes"));
        } else {
            assert_eq!(entries, 0);
            assert!(!root.join("queue/1/completion.proof").try_exists()?);
        }
        Ok(())
    }
}

#[test]
fn chunked_waits_for_terminator_even_after_digest_matches() -> io::Result<()> {
    let (transfer, mut stream) = Transfer::start(CHUNKED, true)?;
    stream.write_all(b"1\r\na\r\n2\r\nbc\r\n")?;
    transfer.in_progress()?;
    stream.write_all(b"0\r\n\r\n")?;
    transfer.finish("Completed")
}

#[test]
fn close_delimited_without_expected_digest() -> io::Result<()> {
    let (transfer, mut stream) = Transfer::start("", false)?;
    stream.write_all(b"abc")?;
    transfer.in_progress()?;
    drop(stream);
    transfer.finish("Completed")
}

#[test]
fn failed_streams_leave_no_output_or_stage() -> io::Result<()> {
    for (headers, body, verify) in [
        (CHUNKED, "3\r\nbad\r\n0\r\n\r\n", true),
        (CHUNKED, "3\r\nabc\r\n", false),
        ("Content-Length: 4\r\n", "abc", false),
    ] {
        let (transfer, mut stream) = Transfer::start(headers, verify)?;
        stream.write_all(body.as_bytes())?;
        drop(stream);
        transfer.finish("Failed")?;
    }
    Ok(())
}

#[test]
fn cancellation_before_final_chunk_discards_stage() -> io::Result<()> {
    let (transfer, mut stream) = Transfer::start(CHUNKED, false)?;
    stream.write_all(b"10000\r\n")?;
    for _ in 0..16 {
        stream.write_all(&[b'x'; 4096])?;
    }
    stream.write_all(b"\r\n")?;
    transfer.in_progress()?;
    assert!(
        cli(transfer.root.path(), &["cancel", "1"])
            .output()?
            .status
            .success()
    );
    stream.write_all(b"0\r\n\r\n")?;
    transfer.finish("Cancelled")
}
