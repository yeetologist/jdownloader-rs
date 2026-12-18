use std::{
    fs,
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(60);

fn cli(state: &Path, home: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_jd-cli"));
    command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::piped())
        .env("HOME", home)
        .env("XDG_DATA_HOME", home.join("data"))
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

struct Env {
    dir: tempfile::TempDir,
}

impl Env {
    fn new() -> io::Result<Self> {
        let dir = tempfile::tempdir()?;
        fs::create_dir(dir.path().join("home"))?;
        fs::create_dir(dir.path().join("dl"))?;
        Ok(Self { dir })
    }

    fn state(&self) -> PathBuf {
        self.dir.path().join("state")
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join("dl").join(name)
    }

    fn command(&self, args: &[&str]) -> Command {
        cli(&self.state(), &self.dir.path().join("home"), args)
    }

    fn run(&self, args: &[&str]) -> io::Result<Output> {
        let mut child = self.command(args).spawn()?;
        drop(child.stdin.take());
        finish(child)
    }

    fn ok(&self, args: &[&str]) -> io::Result<String> {
        let output = self.run(args)?;
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    fn entries(&self) -> io::Result<Vec<serde_json::Value>> {
        let text = self.ok(&["extraction", "list", "--json"])?;
        serde_json::from_str::<Vec<serde_json::Value>>(&text).map_err(io::Error::other)
    }

    fn status(&self, id: u64) -> io::Result<(String, String)> {
        let entries = self.entries()?;
        let entry = entries
            .iter()
            .find(|e| e["id"] == id)
            .ok_or(io::ErrorKind::NotFound)?;
        Ok((
            entry["status"].as_str().unwrap_or_default().to_owned(),
            entry["detail"].as_str().unwrap_or_default().to_owned(),
        ))
    }
}

fn serve(listener: TcpListener, bodies: Vec<Vec<u8>>) -> thread::JoinHandle<io::Result<()>> {
    listener.set_nonblocking(true).ok();
    thread::spawn(move || {
        let started = Instant::now();
        for body in bodies {
            let mut stream: TcpStream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        if started.elapsed() > TIMEOUT {
                            return Err(io::ErrorKind::TimedOut.into());
                        }
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(e) => return Err(e),
                }
            };
            stream.set_nonblocking(false)?;
            let mut request = Vec::new();
            let mut byte = [0];
            while !request.ends_with(b"\r\n\r\n") {
                if stream.read(&mut byte)? == 0 {
                    break;
                }
                request.push(byte[0]);
            }
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )?;
            stream.write_all(&body)?;
        }
        Ok(())
    })
}

fn sevenz(entries: &[(&str, &[u8])], password: Option<&str>) -> io::Result<Vec<u8>> {
    let mut writer =
        sevenz_rust2::ArchiveWriter::new(io::Cursor::new(Vec::new())).map_err(io::Error::other)?;
    if let Some(password) = password {
        writer.set_content_methods(vec![
            sevenz_rust2::encoder_options::AesEncoderOptions::new(password.into()).into(),
            sevenz_rust2::EncoderMethod::LZMA2.into(),
        ]);
    }
    for &(name, data) in entries {
        writer
            .push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(data))
            .map_err(io::Error::other)?;
    }
    Ok(writer.finish().map_err(io::Error::other)?.into_inner())
}

fn tar_header(name: &str, size: u64) -> [u8; 512] {
    let mut header = [0u8; 512];
    header[..name.len()].copy_from_slice(name.as_bytes());
    header[100..108].copy_from_slice(b"0000644\0");
    header[108..116].copy_from_slice(b"0000000\0");
    header[116..124].copy_from_slice(b"0000000\0");
    header[124..136].copy_from_slice(format!("{size:011o}\0").as_bytes());
    header[136..148].copy_from_slice(b"00000000000\0");
    header[156] = b'0';
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    header[148..156].copy_from_slice(b"        ");
    let sum: u32 = header.iter().map(|&b| u32::from(b)).sum();
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    header
}

fn pattern(index: usize, len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| u8::try_from((i * 31 + index * 7) % 251).unwrap_or_default())
        .collect()
}

fn write_tar(path: &Path, files: &[(String, Vec<u8>)]) -> io::Result<()> {
    let mut out = io::BufWriter::new(fs::File::create(path)?);
    for (name, data) in files {
        out.write_all(&tar_header(name, data.len() as u64))?;
        out.write_all(data)?;
        out.write_all(&vec![0; (512 - data.len() % 512) % 512])?;
    }
    out.write_all(&[0; 1024])?;
    out.flush()
}

fn big_tar(path: &Path) -> io::Result<Vec<(String, Vec<u8>)>> {
    let blocks: Vec<Vec<u8>> = (0..7).map(|i| pattern(i, 1 << 16)).collect();
    let files: Vec<(String, Vec<u8>)> = (0..4000)
        .map(|i| (format!("d{:02}/f{i:04}.bin", i % 40), blocks[i % 7].clone()))
        .collect();
    write_tar(path, &files)?;
    Ok(files)
}

fn add(env: &Env, url: &str, output: &Path) -> io::Result<()> {
    env.ok(&[
        "add",
        url,
        "--output",
        output.to_str().ok_or(io::ErrorKind::InvalidInput)?,
    ])?;
    Ok(())
}

fn names(dir: &Path) -> io::Result<Vec<String>> {
    let mut names: Vec<String> = fs::read_dir(dir)?
        .map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned()))
        .collect::<io::Result<_>>()?;
    names.sort();
    Ok(names)
}

#[test]
fn first_volume_from_an_earlier_run_extracts_after_later_parts() -> io::Result<()> {
    let env = Env::new()?;
    let data = sevenz(&[("inside/readme.txt", &pattern(1, 50_000))], None)?;
    let size = data.len().div_ceil(3);
    let parts: Vec<Vec<u8>> = data.chunks(size).map(<[u8]>::to_vec).collect();
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let base = format!("http://{}", listener.local_addr()?);
    let server = serve(listener, parts);
    add(&env, &format!("{base}/v1"), &env.file("set.7z.001"))?;
    let first = env.run(&["start", "--extract", "--jobs", "1"])?;
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert_eq!(
        env.status(1)?,
        (
            "waiting".to_owned(),
            "missing_volume: set.7z.002".to_owned()
        )
    );
    for index in 2..=3 {
        add(
            &env,
            &format!("{base}/v{index}"),
            &env.file(&format!("set.7z.00{index}")),
        )?;
    }
    let output = env.run(&["start", "--extract", "--jobs", "1"])?;
    server.join().map_err(|_| io::ErrorKind::Other)??;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fs::read(env.file("set/inside/readme.txt"))?,
        pattern(1, 50_000)
    );
    assert_eq!(env.status(1)?, ("done".to_owned(), "extracted".to_owned()));
    assert_eq!(
        names(&env.file(""))?,
        ["set", "set.7z.001", "set.7z.002", "set.7z.003"]
    );
    Ok(())
}

#[test]
fn password_prompt_input_is_scoped_and_never_persisted() -> io::Result<()> {
    let env = Env::new()?;
    let secret = "Correct-Horse-7";
    let listener = TcpListener::bind("127.0.0.1:0")?;
    add(
        &env,
        &format!("http://{}/a", listener.local_addr()?),
        &env.file("locked.7z"),
    )?;
    let server = serve(
        listener,
        vec![sevenz(&[("doc.txt", b"classified")], Some(secret))?],
    );
    let output = env
        .command(&["start", "--extract"])
        .env("JD_FILESTER_PASSWORD", secret)
        .output()?;
    server.join().map_err(|_| io::ErrorKind::Other)??;
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("password_required"));
    assert_eq!(env.status(1)?.0, "password");
    env.ok(&["extraction", "retry", "1"])?;
    let mut child = env
        .command(&["extraction", "run", "--passwords-stdin"])
        .spawn()?;
    let line =
        serde_json::json!({"scope": "file", "key": env.file("locked.7z"), "password": secret});
    child
        .stdin
        .take()
        .ok_or(io::ErrorKind::BrokenPipe)?
        .write_all(format!("{line}\n").as_bytes())?;
    let output = finish(child)?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!String::from_utf8_lossy(&output.stdout).contains(secret));
    assert_eq!(fs::read(env.file("locked/doc.txt"))?, b"classified");
    for item in fs::read_dir(env.state())? {
        let bytes = fs::read(item?.path()).unwrap_or_default();
        assert!(!bytes.windows(secret.len()).any(|w| w == secret.as_bytes()));
    }
    let bad = env
        .command(&["extraction", "run", "--passwords-stdin"])
        .spawn()?;
    let mut bad_child = bad;
    bad_child
        .stdin
        .take()
        .ok_or(io::ErrorKind::BrokenPipe)?
        .write_all(b"{\"scope\":\"provider\",\"password\":\"x\"}\n")?;
    let rejected = finish(bad_child)?;
    assert!(!rejected.status.success());
    assert!(!String::from_utf8_lossy(&rejected.stderr).contains('x'));
    Ok(())
}

fn signal(child: &Child, name: &str) -> io::Result<()> {
    let status = Command::new("kill")
        .args([name, &child.id().to_string()])
        .status()?;
    if !status.success() {
        return Err(io::ErrorKind::Other.into());
    }
    Ok(())
}

fn freeze_when_staging(env: &Env, child: &Child) -> io::Result<()> {
    let started = Instant::now();
    loop {
        let staging = names(&env.file(""))?
            .iter()
            .any(|name| name.starts_with(".jd-extract-q1-"));
        if staging {
            return signal(child, "-STOP");
        }
        if started.elapsed() > TIMEOUT {
            return Err(io::ErrorKind::TimedOut.into());
        }
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn killed_extraction_recovers_on_restart_without_partial_output() -> io::Result<()> {
    let env = Env::new()?;
    let files = big_tar(&env.file("bulk.tar"))?;
    env.ok(&[
        "extraction",
        "enqueue",
        env.file("bulk.tar").to_str().unwrap_or_default(),
    ])?;
    let mut child = env.command(&["extraction", "run"]).spawn()?;
    freeze_when_staging(&env, &child)?;
    child.kill()?;
    child.wait()?;
    assert_eq!(env.status(1)?.0, "running");
    let stale: Vec<String> = names(&env.file(""))?
        .into_iter()
        .filter(|n| n.starts_with(".jd-extract-q1-"))
        .collect();
    assert_eq!(stale.len(), 1);
    assert!(!env.file("bulk").exists());
    fs::create_dir(env.file(".jd-extract-unrelated"))?;
    let rerun = env.ok(&["extraction", "run"])?;
    assert!(rerun.contains("1 done"));
    assert_eq!(
        names(&env.file(""))?,
        [".jd-extract-unrelated", "bulk", "bulk.tar"]
    );
    for (name, data) in &files {
        assert_eq!(&fs::read(env.file("bulk").join(name))?, data);
    }
    let entries = env.entries()?;
    assert_eq!(entries[0]["attempts"], 2);
    Ok(())
}

#[test]
fn cancel_from_second_process_keeps_archive_and_leaves_no_output() -> io::Result<()> {
    let env = Env::new()?;
    big_tar(&env.file("bulk.tar"))?;
    let before = fs::read(env.file("bulk.tar"))?;
    env.ok(&[
        "extraction",
        "enqueue",
        env.file("bulk.tar").to_str().unwrap_or_default(),
    ])?;
    let child = env.command(&["extraction", "run"]).spawn()?;
    freeze_when_staging(&env, &child)?;
    let mut cancel = env.command(&["extraction", "cancel", "1"]).spawn()?;
    drop(cancel.stdin.take());
    thread::sleep(Duration::from_millis(200));
    signal(&child, "-CONT")?;
    let requested = finish(cancel)?;
    assert!(String::from_utf8_lossy(&requested.stdout).contains("cancel requested (was running)"));
    let output = finish(child)?;
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 cancelled"));
    assert_eq!(names(&env.file(""))?, ["bulk.tar"]);
    assert_eq!(fs::read(env.file("bulk.tar"))?, before);
    assert!(!env.run(&["extraction", "remove", "7"])?.status.success());
    env.ok(&["extraction", "remove", "1"])?;
    assert_eq!(env.entries()?.len(), 0);
    Ok(())
}

#[test]
fn unsafe_entries_fail_start_and_opt_in_cleanup_uses_verified_volumes() -> io::Result<()> {
    let env = Env::new()?;
    write_tar(
        &env.file("evil.tar"),
        &[("../escape".to_owned(), b"x".to_vec())],
    )?;
    env.ok(&[
        "extraction",
        "enqueue",
        env.file("evil.tar").to_str().unwrap_or_default(),
    ])?;
    let failed = env.run(&["extraction", "run"])?;
    assert!(!failed.status.success());
    assert_eq!(env.status(1)?, ("failed".to_owned(), "unsafe".to_owned()));
    assert!(!env.dir.path().join("escape").exists() && env.file("evil.tar").is_file());
    assert!(
        env.ok(&["extraction", "settings"])?
            .contains("concurrency=1 cleanup=keep existing=fail")
    );
    assert!(
        !env.run(&["extraction", "settings", "--concurrency", "0"])?
            .status
            .success()
    );
    env.ok(&[
        "extraction",
        "settings",
        "--cleanup",
        "trash",
        "--concurrency",
        "2",
    ])?;
    write_tar(
        &env.file("good.tar"),
        &[("a.txt".to_owned(), b"A".to_vec())],
    )?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    add(
        &env,
        &format!("http://{}/g", listener.local_addr()?),
        &env.file("fetched.tar"),
    )?;
    let server = serve(listener, vec![fs::read(env.file("good.tar"))?]);
    fs::remove_file(env.file("good.tar"))?;
    let output = env.run(&["start", "--extract"])?;
    server.join().map_err(|_| io::ErrorKind::Other)??;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        env.status(2)?,
        (
            "done".to_owned(),
            "extracted; trashed 1/1 volumes".to_owned()
        )
    );
    assert_eq!(fs::read(env.file("fetched/a.txt"))?, b"A");
    let trash = env.dir.path().join("home/data/Trash");
    assert!(trash.join("files/fetched.tar").is_file());
    assert!(trash.join("info/fetched.tar.trashinfo").is_file());
    assert_eq!(names(&env.file(""))?, ["evil.tar", "fetched"]);
    Ok(())
}

fn until(mut check: impl FnMut() -> io::Result<bool>) -> io::Result<()> {
    let started = Instant::now();
    while !check()? {
        if started.elapsed() > TIMEOUT {
            return Err(io::ErrorKind::TimedOut.into());
        }
        thread::sleep(Duration::from_millis(40));
    }
    Ok(())
}

#[test]
fn daemon_with_saved_extract_setting_extracts_in_background() -> io::Result<()> {
    let env = Env::new()?;
    fs::create_dir_all(env.state())?;
    fs::write(
        env.state().join("desktop-settings.json"),
        r#"{"version":1,"jobs":1,"per_host":2,"connections":1,"extract":true,"light":false}"#,
    )?;
    write_tar(
        &env.file("source.tar"),
        &[("d/a.txt".to_owned(), b"daemon".to_vec())],
    )?;
    let body = fs::read(env.file("source.tar"))?;
    fs::remove_file(env.file("source.tar"))?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    add(
        &env,
        &format!("http://{}/t", listener.local_addr()?),
        &env.file("bg.tar"),
    )?;
    let server = serve(listener, vec![body]);
    let mut daemon = env.command(&["daemon"]).stdout(Stdio::null()).spawn()?;
    drop(daemon.stdin.take());
    until(|| Ok(env.status(1).is_ok_and(|(status, _)| status == "done")))?;
    server.join().map_err(|_| io::ErrorKind::Other)??;
    assert_eq!(fs::read(env.file("bg/d/a.txt"))?, b"daemon");
    assert!(env.ok(&["daemon-stop"])?.contains("stopping"));
    let status = finish(daemon)?;
    assert!(status.status.success());
    assert_eq!(names(&env.file(""))?, ["bg", "bg.tar"]);
    Ok(())
}
