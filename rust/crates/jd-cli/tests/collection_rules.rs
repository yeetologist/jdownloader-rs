use std::{
    fs,
    io::{self, Write},
    path::Path,
    process::{Command, Stdio},
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn run(dir: &Path, args: &[&str], input: Option<&str>) -> io::Result<String> {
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
    let output = child.wait_with_output()?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        output.status.success(),
        "{args:?}: {stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(stdout)
}

fn rules(package_dir: &Path) -> String {
    serde_json::json!({
        "schema_version": 1,
        "rules": [
            {
                "id": "deny-1", "name": "No samples", "kind": "deny_filter", "enabled": true,
                "op": "contains", "pattern": "sample", "package_name": "", "folder": "",
                "rename": "", "priority": 0
            },
            {
                "id": "pkg-1", "name": "Archives", "kind": "packagizer", "enabled": true,
                "op": "wildcard", "pattern": "127.0.0.1/*.zip", "package_name": "Archives",
                "folder": package_dir.to_string_lossy(), "rename": "", "priority": 2
            },
            {
                "id": "deny-2", "name": "Disabled", "kind": "deny_filter", "enabled": false,
                "op": "contains", "pattern": "keep", "package_name": "", "folder": "",
                "rename": "", "priority": 0
            }
        ]
    })
    .to_string()
}

#[test]
fn desktop_rules_filter_collection_and_place_promoted_links() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let state = root.join("state");
    fs::create_dir_all(&state)?;
    let package_dir = root.join("archives");
    fs::create_dir_all(&package_dir)?;
    fs::write(state.join("collection-rules.json"), rules(&package_dir))?;
    let text = "http://127.0.0.1:9/keep.bin\nhttp://127.0.0.1:9/sample-clip.bin\n\
                http://127.0.0.1:9/set.zip\n";
    let out = run(root, &["grab", "-"], Some(text))?;
    assert!(out.contains("Collected 2 new links"), "{out}");
    assert!(out.contains("Filtered 1 links"), "{out}");
    let filtered = run(root, &["filtered"], None)?;
    assert_eq!(
        filtered.trim(),
        "1 http://127.0.0.1:9/sample-clip.bin No samples"
    );
    let again = run(root, &["grab", "-"], Some(text))?;
    assert!(again.contains("Collected 0 new links"), "{again}");
    assert_eq!(run(root, &["filtered"], None)?.lines().count(), 1);

    run(root, &["add-links", "all"], None)?;
    let list = run(root, &["list"], None)?;
    let zip = list
        .lines()
        .find(|line| line.ends_with("set.zip"))
        .ok_or("missing zip job")?;
    assert!(
        zip.contains(&*package_dir.join("set.zip").to_string_lossy()),
        "{list}"
    );
    let packages = run(root, &["packages"], None)?;
    assert!(packages.contains("Archives"), "{packages}");
    assert!(state.join("live_queue.db").is_file());

    let restored = run(root, &["restore-filtered", "1"], None)?;
    assert!(restored.contains("Restored 1 links"), "{restored}");
    assert_eq!(run(root, &["filtered"], None)?.trim(), "");
    let links = run(root, &["links"], None)?;
    assert!(links.contains("sample-clip.bin"), "{links}");
    Ok(())
}

#[test]
fn collection_without_rules_keeps_every_link() -> TestResult {
    let dir = tempfile::tempdir()?;
    fs::create_dir_all(dir.path().join("state"))?;
    let out = run(
        dir.path(),
        &["grab", "-"],
        Some("http://127.0.0.1:9/a.bin http://127.0.0.1:9/sample.bin"),
    )?;
    assert!(out.contains("Collected 2 new links"), "{out}");
    assert!(!out.contains("Filtered"), "{out}");
    assert!(!dir.path().join("state/filtered-links.json").exists());
    Ok(())
}
