use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::{Command, Output, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct Server {
    base: String,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn body_len(path: &str) -> usize {
    path.rsplit('/')
        .next()
        .and_then(|leaf| leaf.split('-').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(2048)
}

fn reply(mut stream: TcpStream) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let path = line.split_whitespace().nth(1).unwrap_or("/").to_owned();
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? <= 2 {
            break;
        }
    }
    let len = body_len(&path);
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n"
    )?;
    let slow = path.contains("/slow/");
    for chunk in vec![b'x'; len].chunks(16 * 1024) {
        if stream.write_all(chunk).is_err() {
            break;
        }
        if slow {
            thread::sleep(Duration::from_millis(100));
        }
    }
    Ok(())
}

fn server() -> io::Result<Server> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let base = format!("http://{}", listener.local_addr()?);
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let worker = thread::spawn(move || {
        while !flag.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    thread::spawn(move || reply(stream));
                }
                Err(_) => thread::sleep(Duration::from_millis(5)),
            }
        }
    });
    Ok(Server {
        base,
        stop,
        worker: Some(worker),
    })
}

fn exec(dir: &Path, args: &[&str], input: Option<&str>) -> io::Result<Output> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_jd-cli"))
        .current_dir(dir)
        .args(["--state", "state"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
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

fn run(dir: &Path, args: &[&str], input: Option<&str>) -> io::Result<String> {
    let output = exec(dir, args, input)?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        output.status.success(),
        "{args:?}: {stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(stdout)
}

fn ruleset(folder: &Path) -> serde_json::Value {
    serde_json::json!({
        "schema_version": 2,
        "deny_filters": [{
            "id": "tiny", "name": "Tiny", "enabled": true,
            "conditions": {"size": {"op": "max", "bytes": 1000}}
        }],
        "accept_filters": [{
            "id": "keep-key", "name": "Keep key files", "enabled": true,
            "conditions": {"filename": {"op": "contains", "pattern": "key"}}
        }],
        "packagizer": [{
            "id": "show", "name": "Show parts", "enabled": true,
            "conditions": {"filename": {"op": "regex", "pattern": "^\\d+-(\\w+)-part\\.zip$"}},
            "action": {
                "package_name": "Pkg-<jd:orgfilename:1>",
                "download_folder": folder.to_string_lossy(),
                "priority": "high",
                "extraction": "disable",
                "auto_confirm": true
            }
        }]
    })
}

#[test]
fn file_pass_filters_after_check_and_drives_placement() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir_all(root.join("state"))?;
    let packages = root.join("packages");
    fs::create_dir_all(&packages)?;
    fs::write(root.join("rules.json"), ruleset(&packages).to_string())?;
    run(root, &["collection", "import", "rules.json"], None)?;
    let srv = server()?;
    let small = format!("{}/a/512-small.bin", srv.base);
    let zip = format!("{}/a/2000-show-part.zip", srv.base);
    let key = format!("{}/a/100-key.txt", srv.base);
    let out = run(
        root,
        &["grab", "-"],
        Some(&format!("{small}\n{zip}\n{key}\n")),
    )?;
    assert!(out.contains("Collected 3 new links"), "{out}");
    let preview = run(root, &["collection", "explain", "1"], None)?;
    assert!(preview.contains("facts unknown"), "{preview}");
    assert!(preview.contains("url pass: allowed"), "{preview}");

    let checked = run(root, &["check", "1"], None)?;
    assert!(
        checked.starts_with("1 status=200 available=true"),
        "{checked}"
    );
    assert!(
        checked.contains("1 filtered pass=file rule=Tiny"),
        "{checked}"
    );
    let checked = run(root, &["check", "3"], None)?;
    assert!(!checked.contains("filtered"), "{checked}");
    let checked = run(root, &["check", "2"], None)?;
    assert!(checked.contains("result package=Pkg-show"), "{checked}");
    assert!(checked.contains("auto_confirm=true"), "{checked}");
    assert_eq!(run(root, &["links"], None)?.lines().count(), 3);
    let filtered = run(root, &["filtered"], None)?;
    assert_eq!(filtered.trim(), format!("1 {small} Tiny"));

    let refused = exec(root, &["add-links", "1"], None)?;
    assert!(String::from_utf8_lossy(&refused.stderr).contains("filtered"));
    assert_eq!(run(root, &["list"], None)?.trim(), "");

    let explained = run(root, &["collection", "explain", "2"], None)?;
    assert!(
        explained.contains("packagizer Show parts [show]: matched"),
        "{explained}"
    );
    assert!(explained.contains("extraction=off"), "{explained}");
    let dry = run(root, &["collection", "confirm", "--dry-run"], None)?;
    assert!(dry.contains("Auto-confirm eligible 1"), "{dry}");
    run(root, &["collection", "confirm"], None)?;
    let list = run(root, &["list"], None)?;
    assert_eq!(list.lines().count(), 1, "{list}");
    assert!(
        list.contains(&*packages.join("2000-show-part.zip").to_string_lossy()),
        "{list}"
    );
    assert!(run(root, &["packages"], None)?.contains("Pkg-show"));

    let restored = run(root, &["restore-filtered", "1"], None)?;
    assert!(restored.contains("Restored 1 links"), "{restored}");
    let rechecked = run(root, &["check", "1"], None)?;
    assert!(!rechecked.contains("filtered"), "{rechecked}");
    assert_eq!(run(root, &["filtered"], None)?.trim(), "");

    let state: serde_json::Value =
        serde_json::from_str(&run(root, &["collection", "state"], None)?)?;
    assert_eq!(state["schema"], 1);
    assert_eq!(state["inbox"].as_array().map(Vec::len), Some(3));
    assert_eq!(state["inbox"][1]["facts"]["size"], 2000);
    assert_eq!(state["inbox"][1]["duplicates"][0]["place"], "queue");
    assert_eq!(state["rules"].as_array().map(Vec::len), Some(3));
    Ok(())
}

#[test]
fn duplicates_across_queue_are_recoverable_and_weak_hints_stay_hints() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir_all(root.join("state"))?;
    let srv = server()?;
    let queued = format!("{}/q/300-movie.bin", srv.base);
    let output = root.join("movie.bin");
    run(
        root,
        &["add", &queued, "--output", &output.to_string_lossy()],
        None,
    )?;
    let out = run(root, &["grab", "-"], Some(&format!("{queued}#frag\n")))?;
    assert!(out.contains("Collected 0 new links"), "{out}");
    assert!(
        out.contains("Duplicates 1 moved to filtered links"),
        "{out}"
    );
    let filtered = run(root, &["filtered"], None)?;
    assert!(filtered.contains("Duplicate"), "{filtered}");
    run(root, &["restore-filtered", "1"], None)?;
    assert!(run(root, &["links"], None)?.contains("/q/300-movie.bin"));

    let one = format!("{}/x/300-clip.bin", srv.base);
    let two = format!("{}/y/300-clip.bin", srv.base);
    run(root, &["grab", "-"], Some(&format!("{one}\n{two}\n")))?;
    run(root, &["check", "2"], None)?;
    run(root, &["check", "3"], None)?;
    let explained = run(root, &["collection", "explain", "3"], None)?;
    assert!(
        explained.contains("hint possible duplicate of inbox link 2"),
        "{explained}"
    );
    assert!(!explained.contains("\nduplicate "), "{explained}");
    assert_eq!(run(root, &["links"], None)?.lines().count(), 3);
    Ok(())
}

#[test]
fn ruleset_import_validates_previews_orders_and_rolls_back() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir_all(root.join("state"))?;
    let state = root.join("state");
    let bad = serde_json::json!({"schema_version": 2, "deny_filters": [
        {"id": "x", "name": "X", "enabled": true,
         "conditions": {"filename": {"op": "regex", "pattern": "(open"}}}]});
    fs::write(root.join("bad.json"), bad.to_string())?;
    let failed = exec(root, &["collection", "import", "bad.json"], None)?;
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("invalid regex"));
    assert!(!state.join("collection-ruleset.json").exists());

    let doc = serde_json::json!({"schema_version": 2, "deny_filters": [
        {"id": "a", "name": "Thumbs or host", "enabled": true, "conditions": {
            "match_any": true,
            "filename": {"op": "contains", "pattern": "thumb"},
            "host": {"op": "exact", "pattern": "blocked.test"}}},
        {"id": "b", "name": "Second", "enabled": true, "conditions": {
            "source_url": {"op": "contains", "pattern": "never"}}}]});
    fs::write(root.join("good.json"), doc.to_string())?;
    let dry = run(
        root,
        &["collection", "import", "good.json", "--dry-run"],
        None,
    )?;
    assert!(dry.contains("+ Deny a Thumbs or host"), "{dry}");
    assert!(!state.join("collection-ruleset.json").exists());
    run(root, &["collection", "import", "good.json"], None)?;

    let preview = run(
        root,
        &["collection", "preview", "https://blocked.test/file.bin"],
        None,
    )?;
    assert!(
        preview.contains("url pass: filtered by Thumbs or host [a]"),
        "{preview}"
    );
    let preview = run(
        root,
        &[
            "collection",
            "preview",
            "https://ok.test/x.jpg",
            "--name",
            "x_thumb.jpg",
        ],
        None,
    )?;
    assert!(
        preview.contains("file pass: filtered by Thumbs or host"),
        "{preview}"
    );

    run(root, &["collection", "move", "b", "1"], None)?;
    run(root, &["collection", "disable", "a"], None)?;
    let listed = run(root, &["collection", "rules"], None)?;
    assert_eq!(
        listed.lines().collect::<Vec<_>>(),
        [
            "Deny 1 b enabled all Second",
            "Deny 2 a disabled any Thumbs or host"
        ]
    );
    let undo = run(root, &["collection", "rollback"], None)?;
    assert!(undo.contains("enabled false -> true"), "{undo}");
    run(root, &["collection", "export", "out.json"], None)?;
    let again = run(
        root,
        &["collection", "import", "out.json", "--dry-run"],
        None,
    )?;
    assert_eq!(again.trim(), "Dry run: no changes written");

    let desktop = serde_json::json!({"schema_version": 1, "rules": [{
        "id": "d1", "name": "Desk", "kind": "deny_filter", "enabled": true, "op": "contains",
        "pattern": "zzz", "package_name": "", "folder": "", "rename": "", "priority": 0}]});
    fs::write(root.join("desk.json"), desktop.to_string())?;
    let converted = run(
        root,
        &["collection", "import", "desk.json", "--dry-run"],
        None,
    )?;
    assert!(
        converted.contains("converted from desktop rule editor bundle"),
        "{converted}"
    );
    Ok(())
}

fn timed(dir: &Path, args: &[&str], input: Option<&str>) -> io::Result<(String, u128)> {
    let started = Instant::now();
    let out = run(dir, args, input)?;
    Ok((out, started.elapsed().as_millis()))
}

fn fifty_rules() -> serde_json::Value {
    let deny: Vec<_> = (0..25)
        .map(|i| {
            serde_json::json!({"id": format!("d{i}"), "name": format!("Deny {i}"),
            "enabled": true, "conditions": {"filename": {"op": "regex",
            "pattern": format!("^blocked{i}-.*\\.tmp$")}}})
        })
        .collect();
    let packagizer: Vec<_> = (0..25)
        .map(|i| {
            serde_json::json!({"id": format!("p{i}"), "name": format!("Pack {i}"),
            "enabled": true, "conditions": {"source_url": {"op": "contains",
            "pattern": format!("/set{i}/")}}, "action": {"priority": "high"}})
        })
        .collect();
    serde_json::json!({"schema_version": 2, "deny_filters": deny, "packagizer": packagizer})
}

#[test]
fn scale_paste_import_display_and_live_edits_during_transfer() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir_all(root.join("state"))?;
    fs::write(root.join("rules.json"), fifty_rules().to_string())?;
    run(root, &["collection", "import", "rules.json"], None)?;
    let srv = server()?;
    let slow = format!("{}/slow/400000-big.bin", srv.base);
    run(
        root,
        &[
            "add",
            &slow,
            "--output",
            &root.join("big.bin").to_string_lossy(),
        ],
        None,
    )?;
    let mut worker = Command::new(env!("CARGO_BIN_EXE_jd-cli"))
        .current_dir(root)
        .args(["--state", "state", "start"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let pasted = (0..100)
        .map(|i| format!("{}/set{}/p{i}.bin", srv.base, i % 30))
        .collect::<Vec<_>>()
        .join("\n");
    let (out, paste_ms) = timed(root, &["grab", "-"], Some(&pasted))?;
    assert!(out.contains("Collected 100 new links"), "{out}");
    run(root, &["collection", "disable", "d3"], None)?;
    let imported = (0..1000)
        .map(|i| format!("{}/set{}/i{i}.bin", srv.base, i % 30))
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(root.join("import.txt"), &imported)?;
    let (out, import_ms) = timed(root, &["grab", "import.txt"], None)?;
    assert!(out.contains("Collected 1000 new links"), "{out}");
    let (out, repeat_ms) = timed(root, &["grab", "-"], Some(&pasted))?;
    assert!(out.contains("Collected 0 new links"), "{out}");
    let running = worker.try_wait()?.is_none();

    let mut bulk_ms = 0;
    for (part, range) in [(0, 0..3000), (1, 3000..6000), (2, 6000..8900)] {
        let len = range.len();
        let bulk = range
            .map(|i| format!("{}/bulk/{i}.bin", srv.base))
            .collect::<Vec<_>>()
            .join("\n");
        let name = format!("bulk{part}.txt");
        fs::write(root.join(&name), &bulk)?;
        let (out, ms) = timed(root, &["grab", &name], None)?;
        assert!(out.contains(&format!("Collected {len} new links")), "{out}");
        bulk_ms += ms;
    }
    let (links, list_ms) = timed(root, &["links"], None)?;
    assert_eq!(links.lines().count(), 10_000);
    let (state, state_ms) = timed(root, &["collection", "state"], None)?;
    let parsed: serde_json::Value = serde_json::from_str(&state)?;
    assert_eq!(parsed["inbox"].as_array().map(Vec::len), Some(10_000));
    let (explain, explain_ms) = timed(root, &["collection", "explain", "10000"], None)?;
    assert!(explain.contains("Pack"), "{explain}");

    let status = worker.wait()?;
    assert!(status.success());
    assert_eq!(fs::metadata(root.join("big.bin"))?.len(), 400_000);
    eprintln!(
        "COLLECTION_PIPELINE_BASELINES paste_100_ms={paste_ms} import_1000_ms={import_ms} \
         repeat_100_ms={repeat_ms} import_8900_ms={bulk_ms} links_10000_ms={list_ms} \
         state_10000_ms={state_ms} explain_ms={explain_ms} rules=50 transfer_overlapped={running}"
    );
    Ok(())
}
