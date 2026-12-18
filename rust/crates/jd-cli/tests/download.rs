use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

const SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
const OK: &str = "HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nabc";
const FILE: &str = "sample data.bin";
const TIMEOUT: Duration = Duration::from_secs(20);

fn cli(dir: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_jd-cli"));
    command
        .current_dir(dir)
        .env("HOME", dir)
        .env("USERPROFILE", dir)
        .env("TMPDIR", dir)
        .env("TEMP", dir)
        .env("TMP", dir)
        .env("NO_PROXY", "*")
        .env("no_proxy", "*")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .arg("download");
    command
}

fn respond(socket: &mut TcpStream, reply: &str) -> io::Result<()> {
    socket.set_nonblocking(false)?;
    socket.set_read_timeout(Some(TIMEOUT))?;
    let mut lines = BufReader::new(&mut *socket).lines();
    let request = lines
        .next()
        .transpose()?
        .ok_or(io::ErrorKind::UnexpectedEof)?;
    assert!(request.starts_with("GET /file HTTP/1."), "{request}");
    for line in lines {
        let line = line?.to_ascii_lowercase();
        if line.is_empty() {
            return socket.write_all(reply.as_bytes());
        }
        assert!(!line.starts_with("authorization:"));
        assert!(!line.starts_with("cookie:"));
        assert!(!line.starts_with("range:"));
    }
    Err(io::ErrorKind::UnexpectedEof.into())
}

fn listener() -> io::Result<TcpListener> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    Ok(listener)
}

fn run(
    command: &mut Command,
    listener: &TcpListener,
    mut serve: impl FnMut(&mut TcpStream) -> io::Result<()>,
) -> io::Result<Output> {
    let mut child = command.spawn()?;
    let start = Instant::now();
    while child.try_wait()?.is_none() {
        if start.elapsed() > TIMEOUT {
            child.kill()?;
            child.wait()?;
            return Err(io::ErrorKind::TimedOut.into());
        }
        match listener.accept() {
            Ok((mut socket, _)) => serve(&mut socket)?,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(5));
            }
            Err(e) => return Err(e),
        }
    }
    child.wait_with_output()
}

fn exchange(dir: &Path, reply: &str, digest: Option<&str>, race: bool) -> io::Result<Output> {
    let listener = listener()?;
    let url = format!("http://{}/file", listener.local_addr()?);
    let mut command = cli(dir);
    command.args([&url, "--output", FILE]);
    if let Some(hex) = digest {
        command.args(["--sha256", hex]);
    }
    let mut served = false;
    let output = run(&mut command, &listener, |socket| {
        assert!(!served);
        served = true;
        if race {
            fs::write(dir.join(FILE), b"winner")?;
        }
        respond(socket, reply)
    })?;
    assert!(served, "{output:?}");
    Ok(output)
}

#[test]
fn publishes_only_the_requested_file() -> io::Result<()> {
    for digest in [None, Some(SHA256)] {
        let dir = tempfile::tempdir()?;
        let result = exchange(dir.path(), OK, digest, false)?;
        assert!(result.status.success(), "{result:?}");
        assert_eq!(fs::read(dir.path().join(FILE))?, b"abc");
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
    }
    Ok(())
}

#[test]
fn rejects_bad_responses_without_publishing() -> io::Result<()> {
    for (reply, digest) in [
        (
            OK,
            Some("0000000000000000000000000000000000000000000000000000000000000000"),
        ),
        (
            "HTTP/1.1 404 Not Found\r\nContent-Length: 3\r\n\r\nabc",
            None,
        ),
        (
            "HTTP/1.1 206 Partial Content\r\nContent-Length: 3\r\n\r\nabc",
            None,
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Length: 3\r\nContent-Encoding: gzip\r\n\r\nabc",
            None,
        ),
        ("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nabc", None),
        ("HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nabc", None),
    ] {
        let dir = tempfile::tempdir()?;
        let result = exchange(dir.path(), reply, digest, false)?;
        assert!(!result.status.success(), "{result:?}");
        assert!(result.stderr.starts_with(b"jd-cli: "), "{result:?}");
        assert_eq!(fs::read_dir(dir.path())?.count(), 0);
    }
    Ok(())
}

#[test]
fn preserves_a_file_created_during_the_request() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let result = exchange(dir.path(), OK, None, true)?;
    assert!(!result.status.success());
    assert_eq!(fs::read(dir.path().join(FILE))?, b"winner");
    assert_eq!(fs::read_dir(dir.path())?.count(), 1);
    Ok(())
}

#[test]
fn rejects_invalid_input_and_occupied_paths_before_get() -> io::Result<()> {
    let listener = listener()?;
    let addr = listener.local_addr()?;
    let url = format!("http://{addr}/file");
    let credentials = format!("http://user:secret@{addr}/file");
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join(FILE), b"original")?;
    for args in [
        vec![url.as_str(), "--output", FILE],
        vec![&url, "--output", "new", "--sha256", "abc"],
        vec![&url, "--output", "new", "--output", "other"],
        vec![&credentials, "--output", "new"],
        vec![&url],
    ] {
        let result = run(cli(dir.path()).args(args), &listener, |_| {
            Err(io::Error::other("expected rejection before GET"))
        })?;
        assert!(!result.status.success());
        assert!(!String::from_utf8_lossy(&result.stderr).contains("secret"));
    }
    assert_eq!(
        listener.accept().err().map(|e| e.kind()),
        Some(io::ErrorKind::WouldBlock)
    );
    assert_eq!(fs::read(dir.path().join(FILE))?, b"original");
    assert_eq!(fs::read_dir(dir.path())?.count(), 1);
    Ok(())
}
