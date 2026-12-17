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
