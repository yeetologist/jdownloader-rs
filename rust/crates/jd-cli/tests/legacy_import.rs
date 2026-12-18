use serde_json::Value;
use std::{fs, path::PathBuf, process::Command};
use tempfile::tempdir;

fn cli_bin() -> &'static str {
    env!("CARGO_BIN_EXE_jd-cli")
}

fn fixture_cfg() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/legacy-import/cfg")
}

fn run_json(args: &[&str]) -> Value {
    let out = Command::new(cli_bin())
        .args(args)
        .output()
        .unwrap_or_else(|_| unreachable!());
    assert!(
        out.status.success(),
        "cli failed ({args:?}): {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap_or_else(|_| unreachable!())
}

#[test]
fn cli_preview_apply_history_and_rollback_end_to_end() {
    let tmp = tempdir().unwrap_or_else(|_| unreachable!());
    let state_dir = tmp.path().join("state");
    let dest_root = tmp.path().join("downloads");
    fs::create_dir_all(&dest_root).ok();
    let src = fixture_cfg().display().to_string();
    let state = state_dir.display().to_string();
    let map_arg = format!("/synthetic/jd-root/downloads={}", dest_root.display());

    let preview_val = run_json(&[
        "legacy-import",
        "preview",
        "--source",
        &src,
        "--state-dir",
        &state,
        "--map",
        &map_arg,
        "--json",
    ]);
    assert_eq!(preview_val["counts"]["packages"], 1);
    assert_eq!(preview_val["counts"]["download_jobs"], 2);
    assert_eq!(preview_val["counts"]["inbox_links"], 2);
    assert_eq!(preview_val["counts"]["packagizer_rules"], 2);
    assert_eq!(preview_val["counts"]["filter_rules"], 2);
    assert_eq!(preview_val["already_imported_fingerprint"], false);

    let apply_val = run_json(&[
        "legacy-import",
        "apply",
        "--source",
        &src,
        "--state-dir",
        &state,
        "--map",
        &map_arg,
        "--apply-preferences",
        "--json",
    ]);
    assert_eq!(apply_val["packages_imported"], 1);
    assert_eq!(apply_val["jobs_imported"], 2);
    assert_eq!(apply_val["inbox_links_imported"], 2);
    assert_eq!(apply_val["rules_imported"], 4);
    assert_eq!(apply_val["settings_applied"], true);
    let run_id = apply_val["run_id"].as_str().unwrap_or_default().to_owned();
    assert_ne!(run_id, "");

    let repeat_val = run_json(&[
        "legacy-import",
        "preview",
        "--source",
        &src,
        "--state-dir",
        &state,
        "--map",
        &map_arg,
        "--json",
    ]);
    assert_eq!(repeat_val["already_imported_fingerprint"], true);

    let hist_val = run_json(&["legacy-import", "history", "--state-dir", &state, "--json"]);
    assert_eq!(hist_val["runs"].as_array().map(Vec::len), Some(1));

    let rb_val = run_json(&[
        "legacy-import",
        "rollback",
        "--state-dir",
        &state,
        "--run-id",
        &run_id,
        "--json",
    ]);
    assert_eq!(rb_val["jobs_removed"], 2);
    assert_eq!(rb_val["packages_removed"], 1);
    assert_eq!(rb_val["inbox_links_removed"], 2);
    assert_eq!(rb_val["rules_removed"], 4);
    assert_eq!(rb_val["settings_restored"], true);
}

fn run_text(state: &str, args: &[&str], input: &str) -> String {
    use std::io::Write;
    let mut child = Command::new(cli_bin())
        .args(["--state", state])
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap_or_else(|_| unreachable!());
    child
        .stdin
        .take()
        .unwrap_or_else(|| unreachable!())
        .write_all(input.as_bytes())
        .unwrap_or_else(|_| unreachable!());
    let out = child.wait_with_output().unwrap_or_else(|_| unreachable!());
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[tokio::test]
async fn imported_java_rules_drive_live_collection_until_rolled_back() {
    let tmp = tempdir().unwrap_or_else(|_| unreachable!());
    let state_dir = tmp.path().join("state");
    let dest_root = tmp.path().join("downloads");
    fs::create_dir_all(&dest_root).ok();
    let src = fixture_cfg().display().to_string();
    let state = state_dir.display().to_string();
    let map_arg = format!("/synthetic/jd-root/downloads={}", dest_root.display());
    let applied = run_json(&[
        "legacy-import",
        "apply",
        "--source",
        &src,
        "--state-dir",
        &state,
        "--map",
        &map_arg,
        "--json",
    ]);
    let run_id = applied["run_id"].as_str().unwrap_or_default().to_owned();
    let links = "https://mirror.test/setup.tmp https://example.test/notes.tmp \
                 https://example.test/manual.pdf";
    let out = run_text(&state, &["grab", "-"], links);
    assert!(out.contains("Collected 2 new links"), "{out}");
    let filtered = run_text(&state, &["filtered"], "");
    assert!(
        filtered.contains("https://mirror.test/setup.tmp Skip Temp Files"),
        "{filtered}"
    );
    let listed = run_text(&state, &["links"], "");
    let manual = listed
        .lines()
        .find(|l| l.ends_with("manual.pdf"))
        .and_then(|l| l.split_whitespace().next())
        .unwrap_or_else(|| unreachable!())
        .to_owned();
    let promoted = run_text(&state, &["add-link", &manual], "");
    let id: u64 = promoted
        .split_whitespace()
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| unreachable!());
    let live = jd_download::live_queue::LiveQueueStore::open(&state_dir.join("live_queue.db"))
        .await
        .unwrap_or_else(|_| unreachable!());
    let jobs = live.list_jobs().await.unwrap_or_else(|_| unreachable!());
    let entry = jobs
        .iter()
        .find(|j| j.job.0 == id)
        .unwrap_or_else(|| unreachable!());
    assert_eq!(entry.priority, jd_download::live_queue::Priority::High);
    drop(live);
    run_json(&[
        "legacy-import",
        "rollback",
        "--state-dir",
        &state,
        "--run-id",
        &run_id,
        "--json",
    ]);
    run_text(&state, &["clear-filtered"], "");
    let again = run_text(&state, &["grab", "-"], "https://mirror.test/setup.tmp");
    assert!(again.contains("Collected 1 new links"), "{again}");
}
