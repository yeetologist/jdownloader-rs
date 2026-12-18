use std::{
    fs,
    io::{self, Read, Write},
    net::TcpListener,
    path::Path,
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(15);

fn cli(state: &Path, args: &[&str]) -> io::Result<Output> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_jd-cli"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .arg("--state")
        .arg(state)
        .args(args)
        .spawn()?;
    let started = Instant::now();
    loop {
        if child.try_wait()?.is_some() {
            return child.wait_with_output();
        }
        if started.elapsed() > TIMEOUT {
            child.kill()?;
            child.wait()?;
            return Err(io::ErrorKind::TimedOut.into());
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn serve(
    listener: TcpListener,
    head: String,
    body: &'static [u8],
    count: usize,
) -> thread::JoinHandle<io::Result<Vec<String>>> {
    thread::spawn(move || {
        let mut seen = Vec::new();
        let started = Instant::now();
        while seen.len() < count && started.elapsed() < TIMEOUT {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream.set_nonblocking(false)?;
                    stream.set_read_timeout(Some(TIMEOUT))?;
                    let mut request = Vec::new();
                    let mut byte = [0; 1];
                    while !request.ends_with(b"\r\n\r\n") {
                        stream.read_exact(&mut byte)?;
                        request.push(byte[0]);
                    }
                    let text = String::from_utf8_lossy(&request).to_ascii_lowercase();
                    seen.push(
                        text.lines()
                            .find(|l| l.starts_with("range:"))
                            .unwrap_or("-")
                            .to_owned(),
                    );
                    stream.write_all(format!("HTTP/1.1 200 OK\r\n{head}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes())?;
                    stream.write_all(body)?;
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(e) => return Err(e),
            }
        }
        Ok(seen)
    })
}

fn queued(
    name: &str,
    head: &str,
    body: &'static [u8],
) -> io::Result<(bool, String, Option<Vec<u8>>)> {
    let dir = tempfile::tempdir()?;
    let state = dir.path().join("state");
    let output = dir.path().join(name);
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let url = format!("http://{}/{name}", listener.local_addr()?);
    let out = output.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    assert!(
        cli(&state, &["add", &url, "--output", out])?
            .status
            .success()
    );
    let server = serve(listener, head.to_owned(), body, 1);
    let started = cli(&state, &["start"])?;
    server.join().map_err(|_| io::ErrorKind::Other)??;
    let listed = String::from_utf8_lossy(&cli(&state, &["list"])?.stdout).into_owned();
    Ok((started.status.success(), listed, fs::read(&output).ok()))
}

#[test]
fn html_error_page_is_not_published_as_archive() -> io::Result<()> {
    let (ok, listed, file) = queued(
        "archive.zip",
        "Content-Type: text/html\r\n",
        b"<html>offline</html>",
    )?;
    assert!(!ok);
    assert!(listed.contains("Failed"), "{listed}");
    assert_eq!(file, None);
    Ok(())
}

#[test]
fn html_attachment_is_still_a_file() -> io::Result<()> {
    let (ok, listed, file) = queued(
        "page.html",
        "Content-Type: text/html\r\nContent-Disposition: attachment; filename=\"page.html\"\r\n",
        b"<html>page</html>",
    )?;
    assert!(ok);
    assert!(listed.contains("Completed"), "{listed}");
    assert_eq!(file.as_deref(), Some(&b"<html>page</html>"[..]));
    Ok(())
}

#[test]
fn google_hash_mismatch_blocks_publication() -> io::Result<()> {
    let (ok, listed, file) = queued(
        "data.bin",
        "Content-Type: application/octet-stream\r\nX-Goog-Hash: md5=1B2M2Y8AsgTpgAmY7PhCfg==\r\n",
        b"abc",
    )?;
    assert!(!ok);
    assert!(listed.contains("Failed"), "{listed}");
    assert_eq!(file, None);
    Ok(())
}

#[test]
fn google_hash_match_and_untrusted_zero_publish() -> io::Result<()> {
    for hash in [
        "md5=kAFQmDzST7DWlj99KOF/cg==",
        "md5=AAAAAAAAAAAAAAAAAAAAAA==",
    ] {
        let head = format!("Content-Type: application/octet-stream\r\nX-Goog-Hash: {hash}\r\n");
        let (ok, listed, file) = queued("data.bin", &head, b"abc")?;
        assert!(ok, "{hash}");
        assert!(listed.contains("Completed"), "{listed}");
        assert_eq!(file.as_deref(), Some(&b"abc"[..]));
    }
    Ok(())
}

#[test]
fn collected_folder_places_promoted_output() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let state = dir.path().join("state");
    let work = dir.path().join("work");
    fs::create_dir_all(&state)?;
    fs::create_dir_all(&work)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let base = format!("http://{}", listener.local_addr()?);
    let runtime = tokio::runtime::Builder::new_current_thread().build()?;
    runtime.block_on(async {
        let inbox = jd_download::direct::Inbox::open(&state.join("links.db"))
            .await
            .map_err(io::Error::other)?;
        for (name, folder) in [
            ("a.bin", Some("Album/Disc 1")),
            ("b.bin", Some("Album/Disc 2")),
            ("c.bin", None),
        ] {
            let url = url::Url::parse(&format!("{base}/{name}")).map_err(io::Error::other)?;
            inbox
                .insert_in(&url, folder)
                .await
                .map_err(io::Error::other)?;
        }
        Ok::<_, io::Error>(())
    })?;
    let promote = Command::new(env!("CARGO_BIN_EXE_jd-cli"))
        .current_dir(&work)
        .arg("--state")
        .arg(&state)
        .args(["add-links", "all"])
        .output()?;
    assert!(
        promote.status.success(),
        "{}",
        String::from_utf8_lossy(&promote.stderr)
    );
    let listed = String::from_utf8_lossy(&promote.stdout).into_owned();
    assert!(listed.contains("Album/Disc 1/a.bin"), "{listed}");
    assert!(listed.contains("Album/Disc 2/b.bin"), "{listed}");
    assert!(work.join("Album/Disc 1").is_dir());
    assert!(!work.join("Album/Disc 1/a.bin").exists());
    assert!(
        listed
            .lines()
            .any(|l| l.ends_with("/c.bin") && !l.contains("Album")),
        "{listed}"
    );
    Ok(())
}

fn barrier_server(listener: TcpListener, expect: usize) -> thread::JoinHandle<io::Result<usize>> {
    thread::spawn(move || {
        let mut held = Vec::new();
        let started = Instant::now();
        while held.len() < expect && started.elapsed() < Duration::from_secs(3) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream.set_nonblocking(false)?;
                    let mut request = Vec::new();
                    let mut byte = [0; 1];
                    while !request.ends_with(b"\r\n\r\n") {
                        stream.read_exact(&mut byte)?;
                        request.push(byte[0]);
                    }
                    held.push(stream);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(e) => return Err(e),
            }
        }
        let concurrent = held.len();
        for mut stream in held {
            stream.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
        }
        Ok(concurrent)
    })
}

fn concurrent_same_host(start: &[&str]) -> io::Result<usize> {
    let dir = tempfile::tempdir()?;
    let state = dir.path().join("state");
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let base = format!("http://{}", listener.local_addr()?);
    for name in ["a.bin", "b.bin", "c.bin"] {
        let out = dir.path().join(name);
        let out = out.to_str().ok_or(io::ErrorKind::InvalidInput)?;
        assert!(
            cli(&state, &["add", &format!("{base}/{name}"), "--output", out])?
                .status
                .success()
        );
    }
    let server = barrier_server(listener, 3);
    let mut args = vec!["start", "--retries", "1"];
    args.extend_from_slice(start);
    let _ = cli(&state, &args)?;
    server.join().map_err(|_| io::ErrorKind::Other)?
}

#[test]
fn same_host_files_run_together_unless_limited() -> io::Result<()> {
    assert_eq!(concurrent_same_host(&[])?, 3);
    assert_eq!(concurrent_same_host(&["--per-host", "1"])?, 1);
    Ok(())
}

fn states(state: &std::path::Path) -> io::Result<Vec<String>> {
    let runtime = tokio::runtime::Builder::new_current_thread().build()?;
    runtime.block_on(async {
        let catalog = jd_download::catalog::Catalog::open(&state.join("catalog.db"))
            .await
            .map_err(io::Error::other)?;
        Ok(catalog
            .list()
            .await
            .map_err(io::Error::other)?
            .into_iter()
            .map(|j| format!("{:?}", j.state))
            .collect())
    })
}

#[test]
fn single_slot_leaves_waiting_rows_queued_across_a_crash() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let state = dir.path().join("state");
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let base = format!("http://{}", listener.local_addr()?);
    for name in ["a.bin", "b.bin"] {
        let out = dir.path().join(name);
        let out = out.to_str().ok_or(io::ErrorKind::InvalidInput)?;
        assert!(
            cli(&state, &["add", &format!("{base}/{name}"), "--output", out])?
                .status
                .success()
        );
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_jd-cli"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .arg("--state")
        .arg(&state)
        .args(["start", "--jobs", "1"])
        .spawn()?;
    let started = Instant::now();
    let mut held = None;
    while held.is_none() && started.elapsed() < TIMEOUT {
        match listener.accept() {
            Ok((stream, _)) => held = Some(stream),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(5));
            }
            Err(e) => return Err(e),
        }
    }
    assert!(held.is_some());
    thread::sleep(Duration::from_millis(200));
    child.kill()?;
    child.wait()?;
    drop(held);
    assert_eq!(states(&state)?, ["Running", "Queued"]);
    let listed = String::from_utf8_lossy(&cli(&state, &["list"])?.stdout).into_owned();
    assert!(listed.lines().all(|l| l.contains("Queued")), "{listed}");
    Ok(())
}

#[test]
fn header_name_is_used_when_the_url_has_no_safe_leaf() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let state = dir.path().join("state");
    let work = dir.path().join("work");
    fs::create_dir_all(&work)?;
    fs::create_dir_all(&state)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let url = format!("http://{}/", listener.local_addr()?);
    let server = serve(
        listener,
        "Content-Type: application/octet-stream\r\nContent-Disposition: attachment; filename*=UTF-8''r%C3%A9sum%C3%A9.pdf\r\n".into(),
        b"abc",
        1,
    );
    let runtime = tokio::runtime::Builder::new_current_thread().build()?;
    runtime.block_on(async {
        let inbox = jd_download::direct::Inbox::open(&state.join("links.db"))
            .await
            .map_err(io::Error::other)?;
        let link = url::Url::parse(&url).map_err(io::Error::other)?;
        inbox.insert(&link).await.map_err(io::Error::other)
    })?;
    let added = Command::new(env!("CARGO_BIN_EXE_jd-cli"))
        .current_dir(&work)
        .arg("--state")
        .arg(&state)
        .args(["add-link", "1"])
        .output()?;
    server.join().map_err(|_| io::ErrorKind::Other)??;
    assert!(
        added.status.success(),
        "{}",
        String::from_utf8_lossy(&added.stderr)
    );
    let listed = String::from_utf8_lossy(&cli(&state, &["list"])?.stdout).into_owned();
    assert!(listed.trim_end().ends_with("/résumé.pdf"), "{listed}");
    Ok(())
}
