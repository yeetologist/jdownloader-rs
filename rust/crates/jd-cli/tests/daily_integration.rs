use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::Command,
    thread,
};

fn cli(dir: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_jd-cli"));
    command
        .current_dir(dir)
        .args(["--state", "state"])
        .args(args);
    command
}

fn run(dir: &Path, args: &[&str]) -> io::Result<String> {
    let output = cli(dir, args).output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    String::from_utf8(output.stdout).map_err(io::Error::other)
}

fn json(text: &str) -> io::Result<serde_json::Value> {
    serde_json::from_str(text).map_err(io::Error::other)
}

fn state(dir: &Path) -> io::Result<PathBuf> {
    let state = dir.join("state");
    fs::create_dir_all(&state)?;
    Ok(state)
}

#[test]
fn scheduler_applies_insights_profiles_with_host_policies() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let state = state(root)?;
    run(
        root,
        &[
            "profile",
            "save",
            "Night",
            "--speed",
            "512000",
            "--jobs",
            "4",
            "--per-host",
            "2",
            "--connections",
            "2",
        ],
    )?;
    run(
        root,
        &["profile", "host", "Night", "gofile", "--connections", "1"],
    )?;
    run(
        root,
        &[
            "schedule",
            "add",
            "--name",
            "night",
            "--trigger",
            "daily",
            "--time",
            "23:30",
            "--tz",
            "UTC",
            "--missed",
            "run-once",
            "--max-delay",
            "1800",
            "--action",
            "profile",
            "--profile",
            "Night",
        ],
    )?;
    let tick = run(
        root,
        &[
            "schedule",
            "tick",
            "--now",
            "2099-08-01T23:30:10Z",
            "--boot-id",
            "integration",
        ],
    )?;
    assert!(tick.contains("dispatched 1 schedule run(s)"), "{tick}");
    assert_eq!(
        fs::read_to_string(state.join("bandwidth"))?.trim(),
        "512000"
    );
    let settings = json(&fs::read_to_string(state.join("desktop-settings.json"))?)?;
    assert_eq!(settings["jobs"], 4);
    assert_eq!(settings["per_host"], 2);
    assert_eq!(settings["connections"], 2);
    let store = json(&run(root, &["profile", "list", "--json"])?)?;
    assert_eq!(store["active"], "Night");
    let night = &store["profiles"][0];
    assert_eq!(night["global_speed_bps"], 512_000);
    assert_eq!(night["max_per_host"], 2);
    assert_eq!(night["host_policies"][0]["host_pattern"], "gofile");
    let resolved = json(&run(
        root,
        &["profile", "resolve", "https://gofile.io/d/abc", "--json"],
    )?)?;
    assert_eq!(resolved["profile_name"], "Night");
    assert_eq!(resolved["matched_host_pattern"], "gofile");
    Ok(())
}

#[test]
fn automation_written_profiles_keep_their_limits_for_insights() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let state = state(root)?;
    let legacy = serde_json::json!({
        "version": 1,
        "profiles": [{
            "name": "Day",
            "global_limit_bps": 128_000,
            "max_jobs": 2,
            "per_host": 1,
            "connections": 3
        }]
    });
    fs::write(state.join("speed-profiles.json"), legacy.to_string())?;
    let store = json(&run(root, &["profile", "list", "--json"])?)?;
    let day = &store["profiles"][0];
    assert_eq!(day["global_speed_bps"], 128_000);
    assert_eq!(day["max_jobs"], 2);
    assert_eq!(day["max_per_host"], 1);
    assert_eq!(day["max_connections"], 3);
    run(root, &["profile", "activate", "Day"])?;
    assert_eq!(
        fs::read_to_string(state.join("bandwidth"))?.trim(),
        "128000"
    );
    Ok(())
}

#[test]
fn folder_watch_staging_uses_collection_duplicate_tiers() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    state(root)?;
    let watch = root.join("watch");
    let dest = root.join("dest");
    fs::create_dir_all(&watch)?;
    fs::create_dir_all(&dest)?;
    run(
        root,
        &["add", "http://127.0.0.1:9/dup.bin", "--output", "dup.bin"],
    )?;
    let watch_arg = watch.to_string_lossy().into_owned();
    let dest_arg = dest.to_string_lossy().into_owned();
    run(
        root,
        &[
            "watch",
            "add",
            &watch_arg,
            "--destination",
            &dest_arg,
            "--stability",
            "0",
        ],
    )?;
    fs::write(
        watch.join("batch.urls"),
        "http://127.0.0.1:9/dup.bin\nhttp://127.0.0.1:9/new.bin\n",
    )?;
    let scan = json(&run(root, &["watch", "scan", "--root", "1", "--json"])?)?;
    assert_eq!(scan["imported"], 1, "{scan}");
    let links = run(root, &["links"])?;
    assert!(links.contains("new.bin"), "{links}");
    assert!(!links.contains("dup.bin"), "{links}");
    let filtered = run(root, &["filtered"])?;
    assert!(
        filtered.contains("http://127.0.0.1:9/dup.bin"),
        "{filtered}"
    );
    assert!(filtered.contains("Duplicate"), "{filtered}");
    let list = run(root, &["list"])?;
    assert_eq!(list.lines().count(), 1, "{list}");
    Ok(())
}

fn respond(stream: TcpStream, body: &[u8]) -> io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let path = line.split_whitespace().nth(1).unwrap_or("/").to_owned();
    let head = line.starts_with("HEAD ");
    let mut range = None;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? == 0 || header == "\r\n" {
            break;
        }
        if let Some(value) = header.to_ascii_lowercase().strip_prefix("range: bytes=") {
            let (first, last) = value.trim().split_once('-').unwrap_or(("0", ""));
            let start: usize = first.parse().unwrap_or(0);
            let end: usize = last.parse().unwrap_or(body.len() - 1);
            range = Some((start, end.min(body.len() - 1)));
        }
    }
    let mut stream = stream;
    if path.starts_with("/down") {
        return stream.write_all(
            b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
    }
    let (status, start, end) = match range {
        Some((start, end)) => ("206 Partial Content", start, end),
        None => ("200 OK", 0, body.len() - 1),
    };
    let part = &body[start..=end];
    let content_range = if range.is_some() {
        format!("Content-Range: bytes {start}-{end}/{}\r\n", body.len())
    } else {
        String::new()
    };
    let reply = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nETag: \"m1\"\r\nConnection: close\r\n{content_range}\r\n",
        part.len()
    );
    stream.write_all(reply.as_bytes())?;
    if !head {
        stream.write_all(part)?;
    }
    Ok(())
}

fn ranged_server(body: Vec<u8>) -> io::Result<String> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let base = format!("http://{}", listener.local_addr()?);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let body = body.clone();
            thread::spawn(move || respond(stream, &body));
        }
    });
    Ok(base)
}

#[test]
fn verified_mirror_falls_back_over_a_range_capable_server() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    state(root)?;
    let body: Vec<u8> = (0..40_000u32).map(|i| (i % 251) as u8).collect();
    let digest = String::from("8f272ca6d96caedf3d860ff34ed21868f04ce18a2f41686f513c3c989146ca79");
    let base = ranged_server(body.clone())?;
    let primary = format!("{base}/down/m.bin");
    let secondary = format!("{base}/m.bin");
    for (url, priority) in [(primary.as_str(), "10"), (secondary.as_str(), "0")] {
        run(
            root,
            &[
                "mirror",
                "add",
                url,
                "--output",
                "m.bin",
                "--sha256",
                &digest,
                "--priority",
                priority,
            ],
        )?;
    }
    let output = cli(root, &["start"]).output()?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr.contains("panicked"), "{stderr}");
    assert_eq!(fs::read(root.join("m.bin"))?, body);
    Ok(())
}

#[test]
fn folder_watch_processes_links_individually_and_sanitizes_rejections() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    state(root)?;
    let watch = root.join("watch");
    let dest = root.join("dest");
    fs::create_dir_all(&watch)?;
    fs::create_dir_all(&dest)?;
    let watch_arg = watch.to_string_lossy().into_owned();
    let dest_arg = dest.to_string_lossy().into_owned();
    run(
        root,
        &[
            "watch",
            "add",
            &watch_arg,
            "--destination",
            &dest_arg,
            "--stability",
            "0",
        ],
    )?;
    fs::write(
        watch.join("mixed.urls"),
        concat!(
            "http://127.0.0.1:9/ok1.bin\n",
            "http://127.0.0.1:9/secret.bin?token=supersecret123#fragsecret456\n",
            "https://pixeldrain.com/l/PfYpEZVA?embed#item=0\n",
            "https://pixeldrain.eu.cc/#album=PfYpEZVA&item=1\n",
            "https://pixeldrain.eu.cc/api/file/Abc12345\n",
            "http://127.0.0.1:9/ok2.bin\n"
        ),
    )?;
    let scan = json(&run(root, &["watch", "scan", "--root", "1", "--json"])?)?;
    assert_eq!(scan["imported"], 1, "{scan}");
    assert_eq!(scan["rejected"], 0, "{scan}");
    let links = run(root, &["links"])?;
    assert!(links.contains("http://127.0.0.1:9/ok1.bin"), "{links}");
    assert!(links.contains("http://127.0.0.1:9/ok2.bin"), "{links}");
    assert!(
        links.contains("https://pixeldrain.com/l/PfYpEZVA?embed#item=0"),
        "{links}"
    );
    assert!(
        links.contains("https://pixeldrain.eu.cc/#album=PfYpEZVA&item=1"),
        "{links}"
    );
    assert!(
        links.contains("https://pixeldrain.com/u/Abc12345"),
        "{links}"
    );
    assert!(!links.contains("secret.bin"), "{links}");

    let history = run(root, &["watch", "status", "--json"])?;
    assert!(history.contains("rejected 1"), "{history}");
    assert!(
        history.contains("http://127.0.0.1:9/secret.bin"),
        "{history}"
    );
    assert!(!history.contains("supersecret123"), "{history}");
    assert!(!history.contains("fragsecret456"), "{history}");

    fs::write(
        watch.join("only-bad.urls"),
        "http://127.0.0.1:9/onlybad.bin?api_key=leaked999#hidden888\n",
    )?;
    let scan2 = json(&run(root, &["watch", "scan", "--root", "1", "--json"])?)?;
    assert_eq!(scan2["imported"], 0, "{scan2}");
    assert_eq!(scan2["rejected"], 1, "{scan2}");
    let history2 = run(root, &["watch", "status", "--json"])?;
    assert!(!history2.contains("leaked999"), "{history2}");
    assert!(!history2.contains("hidden888"), "{history2}");
    Ok(())
}

#[test]
fn package_resume_and_retry_now_preserve_host_waits_and_server_deadlines() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let state_dir = state(root)?;
    let pkg_dir = root.join("pkg");
    fs::create_dir_all(&pkg_dir)?;
    let pkg_arg = pkg_dir.to_string_lossy().into_owned();
    run(root, &["add-package", "Work", "--folder", &pkg_arg])?;
    for name in ["paused.bin", "tempwait.bin", "serverwait.bin"] {
        let url = format!("http://127.0.0.1:9/{name}");
        run(root, &["add", &url, "--output", name, "--package", "Work"])?;
    }
    run(root, &["pause", "1"])?;

    let now = jd_download::waits::now_ms();
    jd_download::waits::Waits::update(&state_dir, |list| {
        list.defer(
            2,
            "127.0.0.1",
            jd_download::waits::temporary(),
            "http-503",
            now,
        );
        list.defer_with_server_deadline(
            3,
            "127.0.0.1",
            jd_download::waits::with_retry_after(
                jd_download::waits::temporary(),
                Some(std::time::Duration::from_secs(600)),
            ),
            Some(std::time::Duration::from_secs(600)),
            "http-503",
            now,
        );
        list.defer(
            2,
            "blocked.test",
            jd_download::waits::host_blocked(),
            "http-429",
            now,
        );
    })
    .map_err(io::Error::other)?;

    run(root, &["pkg", "resume", "Work"])?;
    assert!(run(root, &["list"])?.contains("1 Queued "));
    let after_resume = json(&run(root, &["waits", "--json"])?)?;
    assert_eq!(after_resume["waits"].as_array().map(Vec::len), Some(3));

    run(root, &["pkg", "retry", "Work"])?;
    let after_retry = json(&run(root, &["waits", "--json"])?)?;
    let rem = after_retry["waits"].as_array().unwrap();
    assert!(!rem.iter().any(|w| w["target"] == 2), "{after_retry}");
    assert!(rem.iter().any(|w| w["target"] == 3), "{after_retry}");
    assert!(
        rem.iter().any(|w| w["target"] == "blocked.test"),
        "{after_retry}"
    );

    assert!(run(root, &["resume", "3"])?.contains("Waiting server-deadline"));
    assert!(run(root, &["retry", "3"])?.contains("Waiting server-deadline"));
    let still = json(&run(root, &["waits", "--json"])?)?;
    assert!(
        still["waits"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["target"] == 3)
    );
    Ok(())
}

#[test]
fn packagizer_auto_creates_safe_missing_subdirs_and_blocks_escapes() -> io::Result<()> {
    use std::io::Write;
    let dir = tempfile::tempdir()?;
    let outside = tempfile::tempdir()?;
    let root = dir.path();
    let state_dir = state(root)?;
    let out = root.join("out");
    fs::create_dir_all(&out)?;

    let safe_sub = out.join("Archives").join("Nested");
    let rules = serde_json::json!({
        "schema_version": 2,
        "packagizer": [{
            "id": "safe-sub",
            "name": "Safe sub",
            "enabled": true,
            "conditions": {"source_url": {"op": "contains", "pattern": "safe.zip"}},
            "action": {
                "package_name": "AutoPkg",
                "download_folder": safe_sub.to_string_lossy()
            }
        }]
    });
    fs::write(root.join("rules.json"), rules.to_string())?;
    run(root, &["collection", "import", "rules.json"])?;

    let mut grab = Command::new(env!("CARGO_BIN_EXE_jd-cli"))
        .current_dir(root)
        .args(["--state", state_dir.to_str().unwrap(), "grab", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    grab.stdin
        .take()
        .unwrap()
        .write_all(b"http://127.0.0.1:9/safe.zip\n")?;
    let grabbed = grab.wait_with_output()?;
    assert!(grabbed.status.success());
    assert!(
        !safe_sub.exists(),
        "must not create folder before promotion"
    );

    run(root, &["add-links", "1"])?;
    assert!(
        safe_sub.is_dir(),
        "safe missing Packagizer subdir should be created at promotion"
    );
    let list = run(root, &["list"])?;
    assert!(
        list.contains(&*safe_sub.join("safe.zip").to_string_lossy()),
        "{list}"
    );

    let unauth = outside.path().join("unauth-sub");
    let bad_rules = serde_json::json!({
        "schema_version": 2,
        "packagizer": [{
            "id": "unauth-sub",
            "name": "Unauth sub",
            "enabled": true,
            "conditions": {"source_url": {"op": "contains", "pattern": "unauth.zip"}},
            "action": {
                "package_name": "UnauthPkg",
                "download_folder": unauth.to_string_lossy()
            }
        }]
    });
    fs::write(root.join("bad.json"), bad_rules.to_string())?;
    run(root, &["collection", "import", "bad.json"])?;
    let mut grab2 = Command::new(env!("CARGO_BIN_EXE_jd-cli"))
        .current_dir(root)
        .args(["--state", state_dir.to_str().unwrap(), "grab", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    grab2
        .stdin
        .take()
        .unwrap()
        .write_all(b"http://127.0.0.1:9/unauth.zip\n")?;
    assert!(grab2.wait_with_output()?.status.success());
    let fail = Command::new(env!("CARGO_BIN_EXE_jd-cli"))
        .current_dir(root)
        .args(["--state", state_dir.to_str().unwrap(), "add-links", "2"])
        .output()?;
    assert!(
        !fail.status.success(),
        "unauthorized missing folder must fail"
    );
    assert!(
        !unauth.exists(),
        "unauthorized missing folder must not be created"
    );
    Ok(())
}
