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

fn successful(state: &Path, args: &[&str]) -> io::Result<String> {
    let output = run(state, args)?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[test]
fn collected_links_use_package_folders_and_priority_across_invocations() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let state = dir.path().join("state");
    let folder = dir.path().join("published");
    let input = dir.path().join("links.html");
    let listener = listener()?;
    let base = url(&listener, "/")?;
    let first = url(&listener, "/first")?;
    fs::write(
        &input,
        format!("{first}\n<a href='/second'>link</a>\n{first}"),
    )?;
    let grab = [
        "grab",
        input.to_str().ok_or(io::ErrorKind::InvalidInput)?,
        "--base",
        &base,
    ];
    assert!(successful(&state, &grab)?.contains("2 new"));
    assert!(successful(&state, &grab)?.contains("0 new"));
    assert_eq!(successful(&state, &["links"])?.lines().count(), 2);
    successful(
        &state,
        &[
            "add-package",
            "priority",
            "--folder",
            folder.to_str().ok_or(io::ErrorKind::InvalidInput)?,
            "--priority",
            "9",
        ],
    )?;
    assert!(successful(&state, &["packages"])?.contains("9 priority"));
    let other = dir.path().join("ordinary");
    successful(
        &state,
        &[
            "add-link",
            "1",
            "--output",
            other.to_str().ok_or(io::ErrorKind::InvalidInput)?,
        ],
    )?;
    assert!(
        !run(&state, &["add-link", "2", "--package", "missing"])?
            .status
            .success()
    );
    successful(&state, &["add-link", "2", "--package", "priority"])?;
    assert!(
        !run(&state, &["add-link", "2", "--package", "priority"])?
            .status
            .success()
    );
    assert!(listener.accept().is_err());
    let server = serve(
        listener,
        vec![
            response("200 OK", "abc", None),
            response("200 OK", "def", None),
        ],
    );
    successful(&state, &["start", "--jobs", "1"])?;
    assert_eq!(
        server.join().map_err(|_| io::ErrorKind::Other)??,
        ["/second", "/first"]
    );
    assert_eq!(fs::read(folder.join("second"))?, b"abc");
    assert_eq!(fs::read(other)?, b"def");
    assert!(successful(&state, &["status"])?.contains("2 Completed 3/3"));
    assert!(successful(&state, &["events"])?.contains("1 Running"));
    Ok(())
}

#[test]
fn saved_bunkr_page_queues_only_the_download() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let state = dir.path().join("state");
    let input = dir.path().join("page.html");
    let args = [
        "grab",
        input.to_str().ok_or(io::ErrorKind::InvalidInput)?,
        "--base",
        "https://bunkr.cr/f/Synthetic",
    ];
    fs::write(&input, "<img src='/thumb.jpg'><a href='/a/album'>Album</a>")?;
    assert!(!run(&state, &args)?.status.success());
    fs::write(
        &input,
        "<img src='/thumb.jpg'><a download href='https://cdn.bunkr.cr/example.zip'>Download</a>",
    )?;
    assert!(successful(&state, &args)?.contains("1 new"));
    assert!(successful(&state, &args)?.contains("0 new"));
    assert_eq!(
        successful(&state, &["links"])?.trim(),
        "1 https://cdn.bunkr.cr/example.zip"
    );
    let result = cli(&state, &["add-link", "1"])
        .current_dir(dir.path())
        .output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(list(&state)?.contains("example.zip"));
    Ok(())
}

#[test]
fn batch_selection_package_edit_and_removal_survive_reopen() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let state = root.join("state");
    let input = root.join("input.txt");
    fs::write(
        &input,
        "https://one.test/first.pdf\nhttps://two.test/skipped.zip\nhttps://one.test/last.pdf\n",
    )?;
    successful(
        &state,
        &["grab", input.to_str().ok_or(io::ErrorKind::InvalidInput)?],
    )?;
    let filtered = successful(&state, &["links", "host:one.test"])?;
    assert_eq!(filtered.lines().count(), 2);
    assert!(filtered.contains("3 https://one.test/last.pdf"));
    assert!(!run(&state, &["remove-links", "1,4"])?.status.success());
    assert_eq!(successful(&state, &["links"])?.lines().count(), 3);
    let docs = root.join("docs");
    successful(
        &state,
        &[
            "add-package",
            "docs",
            "--folder",
            docs.to_str().ok_or(io::ErrorKind::InvalidInput)?,
        ],
    )?;
    successful(&state, &["add-links", "1,3", "--package", "docs"])?;
    let files = list(&state)?;
    assert_eq!(files.lines().count(), 2);
    assert!(files.contains("first.pdf"));
    assert!(!files.contains("skipped.zip"));
    successful(
        &state,
        &[
            "edit-package",
            "docs",
            "--name",
            "manuals",
            "--priority",
            "12",
            "--folder",
            root.to_str().ok_or(io::ErrorKind::InvalidInput)?,
        ],
    )?;
    assert!(successful(&state, &["packages"])?.starts_with("12 manuals "));
    assert_eq!(files, list(&state)?);
    assert!(
        !run(&state, &["remove-package", "manuals"])?
            .status
            .success()
    );
    for id in ["1", "2"] {
        successful(&state, &["unbind", id])?;
    }
    successful(&state, &["remove-package", "manuals"])?;
    assert_eq!(successful(&state, &["packages"])?, "");
    successful(&state, &["remove-links", "text:pdf"])?;
    assert_eq!(
        successful(&state, &["links"])?.trim(),
        "1 https://two.test/skipped.zip"
    );
    assert_eq!(files, list(&state)?);
    Ok(())
}

#[test]
fn invalid_temporary_input_never_enters_queue_or_diagnostics() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let state = dir.path().join("state");
    let mut child = cli(&state, &["download-temporary", "--output", "file.bin"])
        .current_dir(dir.path())
        .stdin(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .ok_or(io::ErrorKind::BrokenPipe)?
        .write_all(b"https://unrelated.test/x?value=private-marker\n")?;
    let result = finish(child)?;
    assert!(!result.status.success());
    assert!(!String::from_utf8_lossy(&result.stderr).contains("private-marker"));
    assert!(!state.exists());
    assert!(!dir.path().join("file.bin").exists());
    Ok(())
}

#[test]
fn serve_starts_only_after_binding() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let state = directory.path().join("state");
    let output = directory.path().join("result.bin");
    let busy = listener()?;
    let port = busy.local_addr()?.port().to_string();
    let source = listener()?;
    assert!(
        add(&state, &url(&source, "/file")?, &output)?
            .status
            .success()
    );
    let server = serve(source, vec![response("200 OK", "abc", None)]);
    assert!(!run(&state, &["serve", &port, "--start"])?.status.success());
    assert!(list(&state)?.contains("Queued"));
    let report = successful(&state, &["serve", "0", "--start"])?;
    assert!(report.contains("Listening on http://127.0.0.1:"));
    assert!(report.contains("Completed"));
    assert_eq!(
        server.join().map_err(|_| io::ErrorKind::Other)??,
        vec!["/file"]
    );
    assert_eq!(fs::read(output)?, b"abc");
    Ok(())
}

#[test]
fn check_reports_metadata_without_queuing() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let state = directory.path().join("state");
    let input = directory.path().join("links.txt");
    let source = listener()?;
    fs::write(&input, url(&source, "/sample.bin")?)?;
    successful(
        &state,
        &["grab", input.to_str().ok_or(io::ErrorKind::InvalidInput)?],
    )?;
    let server = serve(source, vec![response("200 OK", "abc", None)]);
    let report = successful(&state, &["check", "1"])?;
    assert!(report.contains("status=200 available=true"));
    assert!(report.contains("length=3 filename=sample.bin"));
    assert_eq!(
        server.join().map_err(|_| io::ErrorKind::Other)??,
        vec!["/sample.bin"]
    );
    assert!(!state.join("catalog.db").exists());
    Ok(())
}

#[test]
fn extraction_is_opt_in_and_failure_keeps_published_archive() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let state = dir.path().join("state");
    for (name, flags, success) in [
        ("untouched.zip", vec!["start"], true),
        ("broken.zip", vec!["start", "--extract"], false),
        ("ordinary.bin", vec!["start", "--extract"], true),
        ("broken.7z", vec!["start", "--extract"], false),
        ("volume.7z.001", vec!["start", "--extract"], true),
    ] {
        let source = listener()?;
        let output = dir.path().join(name);
        assert!(
            add(&state, &url(&source, "/file")?, &output)?
                .status
                .success()
        );
        let server = serve(source, vec![response("200 OK", "abc", None)]);
        let result = run(&state, &flags)?;
        server.join().map_err(|_| io::ErrorKind::Other)??;
        assert_eq!(result.status.success(), success);
        assert_eq!(fs::read(output)?, b"abc");
    }
    assert_eq!(list(&state)?.matches("Completed").count(), 5);
    let mut names: Vec<_> = fs::read_dir(dir.path())?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect::<io::Result<_>>()?;
    names.sort();
    assert_eq!(
        names,
        [
            "broken.7z",
            "broken.zip",
            "ordinary.bin",
            "state",
            "untouched.zip",
            "volume.7z.001"
        ]
    );
    Ok(())
}

#[test]
fn manual_extract_publishes_7z_and_keeps_source() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("bundle.7z");
    let dest = dir.path().join("out");
    let mut writer =
        sevenz_rust2::ArchiveWriter::new(io::Cursor::new(Vec::new())).map_err(io::Error::other)?;
    writer
        .push_archive_entry(
            sevenz_rust2::ArchiveEntry::new_file("docs/readme"),
            Some(&b"hello"[..]),
        )
        .map_err(io::Error::other)?;
    let bytes = writer.finish()?.into_inner();
    fs::write(&source, &bytes)?;
    let paths = [source.to_str(), dest.to_str()];
    let [Some(source_arg), Some(dest_arg)] = paths else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    successful(
        &dir.path().join("state"),
        &["extract", source_arg, dest_arg],
    )?;
    assert_eq!(fs::read(dest.join("docs/readme"))?, b"hello");
    assert_eq!(fs::read(&source)?, bytes);
    assert!(
        !run(
            &dir.path().join("state"),
            &["extract", source_arg, dest_arg]
        )?
        .status
        .success()
    );
    Ok(())
}

#[test]
fn forget_unbinds_and_preserves_history_events_and_output() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let state = temp.path().join("state");
    let folder = temp.path().join("published");
    let output = folder.join("file.bin");
    let listener = listener()?;
    let address = url(&listener, "/file.bin")?;
    successful(
        &state,
        &[
            "add-package",
            "docs",
            "--folder",
            folder.to_str().ok_or(io::ErrorKind::InvalidInput)?,
        ],
    )?;
    successful(&state, &["add", &address, "--package", "docs"])?;
    assert!(!run(&state, &["forget", "1"])?.status.success());
    assert!(!run(&state, &["remove-package", "docs"])?.status.success());
    assert_eq!(successful(&state, &["history"])?, "");
    let server = serve(listener, vec![response("200 OK", "abc", None)]);
    successful(&state, &["start"])?;
    server.join().map_err(|_| io::ErrorKind::Other)??;
    let history = successful(&state, &["history"])?;
    let events = successful(&state, &["events"])?;
    assert!(history.starts_with("1 Completed "));
    assert!(!history.contains(&address));
    successful(&state, &["forget", "1"])?;
    assert_eq!(successful(&state, &["list"])?, "");
    assert_eq!(successful(&state, &["status"])?, "");
    assert_eq!(successful(&state, &["events"])?, events);
    assert_eq!(successful(&state, &["history"])?, history);
    successful(&state, &["remove-package", "docs"])?;
    assert_eq!(fs::read(output)?, b"abc");
    Ok(())
}

#[test]
fn forget_cleans_only_known_cancelled_job_files() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let state = temp.path().join("state");
    let output = temp.path().join("target");
    let address = "https://example.test/item";
    assert!(add(&state, address, &output)?.status.success());
    successful(&state, &["cancel", "1"])?;
    let dir = state.join("1");
    fs::create_dir(dir.join("range"))?;
    fs::create_dir(dir.join("segments"))?;
    let partials = [
        "range/payload.part",
        "range/binding",
        "range/checkpoint.db",
        "sequential.part",
        "sequential.checkpoint",
        "segments/0000000000000000.chunk",
    ];
    for name in partials {
        fs::write(dir.join(name), b"partial")?;
    }
    let others = ["other.part", "range/other", "segments/other.chunk"];
    for name in others {
        fs::write(dir.join(name), b"preserve")?;
    }
    let lock = fs::File::open(state.join("queue.lock"))?;
    lock.lock()?;
    assert!(!run(&state, &["forget", "1"])?.status.success());
    drop(lock);
    successful(&state, &["forget", "1"])?;
    assert!(!run(&state, &["forget", "1"])?.status.success());
    for name in partials {
        assert!(!dir.join(name).try_exists()?);
    }
    for name in others {
        assert_eq!(fs::read(dir.join(name))?, b"preserve");
    }
    assert!(add(&state, address, &output)?.status.success());
    assert!(list(&state)?.starts_with("2 Queued "));
    assert!(successful(&state, &["history"])?.starts_with("1 Cancelled "));
    Ok(())
}

#[cfg(unix)]
#[test]
fn forget_refuses_links_and_keeps_reservation_for_retry() -> io::Result<()> {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir()?;
    let state = temp.path().join("state");
    let output = temp.path().join("payload.part");
    assert!(
        add(&state, "https://example.test/item", &output)?
            .status
            .success()
    );
    successful(&state, &["cancel", "1"])?;
    fs::write(&output, b"preserve")?;
    let dir = state.join("1");
    let range = dir.join("range");
    symlink(temp.path(), &range)?;
    assert!(!run(&state, &["forget", "1"])?.status.success());
    fs::remove_file(range)?;
    let part = dir.join("sequential.part");
    symlink(&output, &part)?;
    assert!(!run(&state, &["forget", "1"])?.status.success());
    fs::remove_file(&part)?;
    fs::hard_link(&output, &part)?;
    assert!(!run(&state, &["forget", "1"])?.status.success());
    fs::remove_file(part)?;
    assert!(list(&state)?.starts_with("1 Cancelled "));
    successful(&state, &["forget", "1"])?;
    assert_eq!(fs::read(output)?, b"preserve");
    Ok(())
}

fn queued(directory: &Path, name: &str) -> io::Result<(std::path::PathBuf, TcpListener)> {
    let state = directory.join("state");
    let listener = listener()?;
    let added = add(&state, &url(&listener, "/file")?, &directory.join(name))?;
    assert!(added.status.success());
    Ok((state, listener))
}

fn accept(listener: &TcpListener) -> io::Result<TcpStream> {
    let started = Instant::now();
    loop {
        match listener.accept() {
            Ok((mut stream, _)) => {
                stream.set_nonblocking(false)?;
                request_path(&mut stream)?;
                return Ok(stream);
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock && started.elapsed() < TIMEOUT => {
                thread::sleep(Duration::from_millis(5));
            }
            Err(e) => return Err(e),
        }
    }
}

#[test]
fn stalled_body_fails_after_configured_timeout() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let (state, listener) = queued(directory.path(), "stalled.bin")?;
    let child = cli(&state, &["start", "--stall-timeout", "1", "--retries", "1"]).spawn()?;
    let started = Instant::now();
    let mut stream = accept(&listener)?;
    stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nabc")?;
    let output = finish(child)?;
    assert!(!output.status.success());
    assert!(started.elapsed() < Duration::from_secs(6));
    assert!(String::from_utf8_lossy(&output.stderr).contains("timeout"));
    assert!(list(&state)?.contains("Failed"));
    assert!(!directory.path().join("stalled.bin").exists());
    drop(stream);
    Ok(())
}

#[test]
fn retry_count_limits_requests_after_server_delay() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let (state, listener) = queued(directory.path(), "busy.bin")?;
    let busy = "HTTP/1.1 503 Service Unavailable\r\nRetry-After: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let server = serve(listener, vec![busy.to_owned(), busy.to_owned()]);
    let started = Instant::now();
    let output = run(&state, &["start", "--retries", "2"])?;
    assert!(!output.status.success());
    assert!(started.elapsed() >= Duration::from_secs(1));
    assert_eq!(server.join().map_err(|_| io::ErrorKind::Other)??.len(), 2);
    assert!(list(&state)?.contains("Failed"));
    Ok(())
}

#[test]
fn insufficient_disk_space_fails_before_writing() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let (state, listener) = queued(directory.path(), "huge.bin")?;
    let child = cli(&state, &["start", "--retries", "1"]).spawn()?;
    let mut stream = accept(&listener)?;
    stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1125899906842624\r\n\r\nabc")?;
    let output = finish(child)?;
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("insufficient disk space"));
    assert!(!directory.path().join("huge.bin").exists());
    drop(stream);
    Ok(())
}

#[test]
fn logs_record_sanitized_attempts_with_actions() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let state = directory.path().join("state");
    let output = directory.path().join("secret-name.bin");
    let listener = listener()?;
    let address = url(&listener, "/private/file?token=hunter2")?;
    let address = address.replace("?token=hunter2", "");
    assert!(add(&state, &address, &output)?.status.success());
    let server = serve(listener, vec![response("404 Not Found", "", None)]);
    assert!(!run(&state, &["start"])?.status.success());
    server.join().map_err(|_| io::ErrorKind::Other)??;
    assert!(run(&state, &["resume", "1"])?.status.success());
    assert!(!run(&state, &["start"])?.status.success());

    let logs = successful(&state, &["logs"])?;
    let lines: Vec<Vec<&str>> = logs.lines().map(|l| l.split('\t').collect()).collect();
    assert_eq!(lines.len(), 2, "{logs}");
    assert_eq!(lines[0][..2], ["1", "1"]);
    assert_eq!(lines[0][3..6], ["Failed", "not-found", "http-404"]);
    assert_eq!(lines[1][..2], ["1", "2"]);
    assert_eq!(lines[1][3..5], ["Failed", "network"]);
    assert!(lines.iter().all(|l| l.len() == 7 && !l[6].is_empty()));
    let stored = fs::read_to_string(state.join("diagnostics.log"))?;
    for text in [&logs, &stored] {
        assert!(!text.contains("127.0.0.1"));
        assert!(!text.contains("private"));
        assert!(!text.contains("secret-name"));
        assert!(!text.contains('/'));
    }
    assert_eq!(successful(&state, &["logs", "2"])?, "");
    assert_eq!(successful(&state, &["logs", "1"])?, logs);
    Ok(())
}
