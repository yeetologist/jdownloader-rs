use std::{
    fs,
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::Stdio,
    process::{Child, Command, Output},
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(10);
const DIGEST: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

fn cli(state: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_jd-cli"));
    command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .arg("--state")
        .arg(state)
        .args(args);
    command
}

fn finish(mut child: Child) -> io::Result<Output> {
    let started = Instant::now();
    loop {
        if child.try_wait()?.is_some() {
            return child.wait_with_output();
        }
        if started.elapsed() > TIMEOUT {
            child.kill()?;
            child.wait()?;
            return Err(io::Error::new(io::ErrorKind::TimedOut, "CLI timed out"));
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn run(state: &Path, args: &[&str]) -> io::Result<Output> {
    finish(cli(state, args).spawn()?)
}

fn add(state: &Path, url: &str, output: &Path) -> io::Result<Output> {
    let output = output.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    run(state, &["add", url, "--output", output])
}

fn list(state: &Path) -> io::Result<String> {
    let output = run(state, &["list"])?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn listener() -> io::Result<TcpListener> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    Ok(listener)
}

fn url(listener: &TcpListener, path: &str) -> io::Result<String> {
    Ok(format!("http://{}{path}", listener.local_addr()?))
}

fn serve(
    listener: TcpListener,
    responses: Vec<String>,
) -> thread::JoinHandle<io::Result<Vec<String>>> {
    thread::spawn(move || {
        let mut paths = Vec::new();
        let started = Instant::now();
        for reply in responses {
            loop {
                if started.elapsed() > TIMEOUT {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        stream.set_nonblocking(false)?;
                        paths.push(request_path(&mut stream)?);
                        stream.write_all(reply.as_bytes())?;
                        break;
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(paths)
    })
}

fn request_path(stream: &mut TcpStream) -> io::Result<String> {
    stream.set_read_timeout(Some(TIMEOUT))?;
    let mut request = Vec::new();
    let mut byte = [0; 1];
    while !request.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte)?;
        request.push(byte[0]);
    }
    let line = request
        .split(|byte| *byte == b'\n')
        .next()
        .ok_or(io::ErrorKind::InvalidData)?;
    let text = String::from_utf8_lossy(line);
    text.split_whitespace()
        .nth(1)
        .map(str::to_owned)
        .ok_or_else(|| io::ErrorKind::InvalidData.into())
}

fn response(status: &str, body: &str, location: Option<&str>) -> String {
    let redirect = location.map_or(String::new(), |value| format!("Location: {value}\r\n"));
    format!(
        "HTTP/1.1 {status}\r\n{redirect}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[test]
fn add_list_and_start_persist_a_queued_job() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let state = directory.path().join("state");
    let output = directory.path().join("result.bin");
    let listener = listener()?;
    let address = url(&listener, "/file")?;
    let added = add(&state, &address, &output)?;
    assert!(
        added.status.success(),
        "{}",
        String::from_utf8_lossy(&added.stderr)
    );
    let text = list(&state)?;
    assert!(text.contains("Queued"));
    assert!(text.contains('1'));
    let server = serve(listener, vec![response("200 OK", "abc", None)]);
    assert!(
        run(&state, &["start", "--jobs", "1", "--per-host", "1"])?
            .status
            .success()
    );
    assert_eq!(
        server.join().map_err(|_| io::ErrorKind::Other)??,
        vec!["/file"]
    );
    assert_eq!(fs::read(&output)?, b"abc");
    assert!(list(&state)?.contains("Completed"));
    Ok(())
}

#[test]
fn pause_and_resume_control_dispatch() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let state = directory.path().join("state");
    let output = directory.path().join("paused.bin");
    let listener = listener()?;
    let address = url(&listener, "/file")?;
    let added = add(&state, &address, &output)?;
    assert!(
        added.status.success(),
        "{}",
        String::from_utf8_lossy(&added.stderr)
    );
    assert!(run(&state, &["pause", "1"])?.status.success());
    assert!(run(&state, &["start"])?.status.success());
    assert!(list(&state)?.contains("Paused"));
    assert!(listener.accept().is_err());
    assert!(run(&state, &["resume", "1"])?.status.success());
    let server = serve(listener, vec![response("200 OK", "abc", None)]);
    assert!(run(&state, &["start"])?.status.success());
    assert_eq!(
        server.join().map_err(|_| io::ErrorKind::Other)??,
        vec!["/file"]
    );
    Ok(())
}

#[test]
fn cancel_prevents_dispatch() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let state = directory.path().join("state");
    let output = directory.path().join("cancelled.bin");
    let listener = listener()?;
    let address = url(&listener, "/file")?;
    let added = add(&state, &address, &output)?;
    assert!(
        added.status.success(),
        "{}",
        String::from_utf8_lossy(&added.stderr)
    );
    assert!(run(&state, &["cancel", "1"])?.status.success());
    assert!(run(&state, &["start"])?.status.success());
    assert!(list(&state)?.contains("Cancelled"));
    assert!(listener.accept().is_err());
    assert!(!output.exists());
    Ok(())
}

#[test]
fn follows_same_origin_redirect_and_retries_temporary_failure() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let state = directory.path().join("state");
    let output = directory.path().join("redirect.bin");
    let listener = listener()?;
    let address = url(&listener, "/start")?;
    let added = add(&state, &address, &output)?;
    assert!(
        added.status.success(),
        "{}",
        String::from_utf8_lossy(&added.stderr)
    );
    let responses = vec![
        response("302 Found", "", Some("/final")),
        response("503 Service Unavailable", "", None),
        response("200 OK", "abc", None),
    ];
    let server = serve(listener, responses);
    assert!(
        run(&state, &["start", "--jobs", "1", "--per-host", "1"])?
            .status
            .success()
    );
    assert_eq!(
        server.join().map_err(|_| io::ErrorKind::Other)??,
        vec!["/start", "/final", "/start"]
    );
    assert_eq!(fs::read(output)?, b"abc");
    Ok(())
}

#[test]
fn digest_mismatch_fails_without_clobbering_output() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let state = directory.path().join("state");
    let output = directory.path().join("existing.bin");

    let listener = listener()?;
    let address = url(&listener, "/file")?;
    let output_text = output.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    let add_args = [
        "add",
        address.as_str(),
        "--output",
        output_text,
        "--sha256",
        DIGEST,
    ];
    assert!(run(&state, &add_args)?.status.success());
    let server = serve(listener, vec![response("200 OK", "wrong", None)]);
    let result = run(&state, &["start"])?;
    assert!(!result.status.success());
    assert_eq!(
        server.join().map_err(|_| io::ErrorKind::Other)??,
        vec!["/file"]
    );
    assert!(!output.exists());
    fs::write(&output, b"winner")?;
    assert!(!run(&state, &add_args)?.status.success());
    assert_eq!(fs::read(output)?, b"winner");
    assert!(list(&state)?.contains("Failed"));
    Ok(())
}
