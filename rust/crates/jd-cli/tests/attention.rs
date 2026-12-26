use serde_json::Value;
use std::{
    io::{self, Read, Write},
    net::TcpListener,
    path::Path,
    process::{Command, Output},
    thread,
};

fn cli(state: &Path, args: &[&str]) -> io::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_jd-cli"))
        .arg("--state")
        .arg(state)
        .args(args)
        .output()
}

fn spawn_single_server(
    body: &'static [u8],
    status_line: &'static str,
) -> io::Result<(String, thread::JoinHandle<()>)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let handle = thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut req = [0_u8; 4096];
            let _ = stream.read(&mut req);
            let resp = format!(
                "{status_line}\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.write_all(body);
            let _ = stream.flush();
        }
    });
    Ok((format!("http://127.0.0.1:{}/ok.bin", addr.port()), handle))
}

#[test]
fn attention_workflow_decisions_slot_release_and_diagnostics() {
    let state = tempfile::tempdir().unwrap();
    let out_dir = tempfile::tempdir().unwrap();
    let (ok_url, handle) = spawn_single_server(b"sibling-ok-bytes", "HTTP/1.1 200 OK").unwrap();

    let blocked_out = out_dir.path().join("blocked.bin");
    let ok_out = out_dir.path().join("ok.bin");

    let add1 = cli(
        state.path(),
        &[
            "add",
            "http://127.0.0.1:9/blocked.bin",
            "--output",
            blocked_out.to_str().unwrap(),
        ],
    )
    .unwrap();
    assert!(
        add1.status.success(),
        "{}",
        String::from_utf8_lossy(&add1.stderr)
    );

    let add2 = cli(
        state.path(),
        &["add", &ok_url, "--output", ok_out.to_str().unwrap()],
    )
    .unwrap();
    assert!(
        add2.status.success(),
        "{}",
        String::from_utf8_lossy(&add2.stderr)
    );

    jd_download::attention::record(
        state.path(),
        jd_download::attention::NewAttention {
            subject: jd_download::attention::Subject::Job(1),
            provider: "KatFile".to_owned(),
            source_url: "http://user:supersecret@127.0.0.1:9/blocked.bin#frag".to_owned(),
            filename: Some("blocked.bin".to_owned()),
            expected_size: Some(1024),
            expected_sha256: None,
            expected_md5: None,
            detection: jd_download::providers::Detection::from_kind(
                jd_download::providers::DetectionKind::Turnstile,
            ),
            retry_after_ms: None,
            ttl_ms: Some(300_000),
        },
        jd_download::attention::now_ms(),
    )
    .expect("record attention");

    let start = cli(state.path(), &["start", "--jobs", "1", "--defer"]).unwrap();
    assert!(
        start.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&start.stdout),
        String::from_utf8_lossy(&start.stderr)
    );
    handle.join().unwrap();

    assert!(!blocked_out.exists());
    assert_eq!(std::fs::read(&ok_out).unwrap(), b"sibling-ok-bytes");

    let raw_file =
        std::fs::read_to_string(state.path().join(jd_download::attention::FILE)).unwrap();
    assert!(!raw_file.contains("supersecret"));

    let listed = cli(state.path(), &["attention", "--json"]).unwrap();
    assert!(listed.status.success());
    let parsed: Value = serde_json::from_slice(&listed.stdout).unwrap();
    assert_eq!(parsed["summary"]["pending"], 1);
    assert_eq!(parsed["summary"]["downloads"], 1);
    assert_eq!(parsed["items"][0]["id"], "job:1");
    assert_eq!(parsed["items"][0]["detection"], "turnstile");

    let open = cli(state.path(), &["attention", "open-url", "job:1"]).unwrap();
    assert!(open.status.success());
    assert_eq!(
        String::from_utf8_lossy(&open.stdout).trim(),
        "http://127.0.0.1:9/blocked.bin"
    );

    let diag = cli(state.path(), &["troubleshoot", "--json"]).unwrap();
    assert!(diag.status.success());
    let diag_json: Value = serde_json::from_slice(&diag.stdout).unwrap();
    assert_eq!(diag_json["attention"]["pending"], 1);
    assert_eq!(diag_json["attention"]["downloads"], 1);

    let skip = cli(state.path(), &["attention", "skip", "job:1", "--json"]).unwrap();
    assert!(skip.status.success());
    let skip_json: Value = serde_json::from_slice(&skip.stdout).unwrap();
    assert_eq!(skip_json["workflow"], "skipped");

    let cancel = cli(state.path(), &["attention", "cancel", "job:1", "--json"]).unwrap();
    assert!(cancel.status.success());
    let cancel_json: Value = serde_json::from_slice(&cancel.stdout).unwrap();
    assert_eq!(cancel_json["workflow"], "cancelled");
}

#[test]
fn manual_completion_verifies_digest_preserves_partial_until_publish_and_is_idempotent() {
    let state = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let dst = work.path().join("archive.bin");
    let src_bad = work.path().join("wrong.bin");
    let src_good = work.path().join("browser_good.bin");
    let part = work.path().join("archive.bin.part");

    let payload = b"authentic-browser-downloaded-payload";
    std::fs::write(&src_bad, b"corrupted").unwrap();
    std::fs::write(&src_good, payload).unwrap();
    std::fs::write(&part, b"prior-partial-bytes").unwrap();

    let computed = "b6ba9b1c5970e426ba167469217b7db019e0f38134976151eb77e5b641f65f4c".to_owned();

    let add = cli(
        state.path(),
        &[
            "add",
            "http://127.0.0.1:9/archive.bin",
            "--output",
            dst.to_str().unwrap(),
            "--sha256",
            &computed,
        ],
    )
    .unwrap();
    assert!(
        add.status.success(),
        "{}",
        String::from_utf8_lossy(&add.stderr)
    );

    jd_download::attention::record(
        state.path(),
        jd_download::attention::NewAttention {
            subject: jd_download::attention::Subject::Job(1),
            provider: "Direct".to_owned(),
            source_url: "http://127.0.0.1:9/archive.bin".to_owned(),
            filename: Some("archive.bin".to_owned()),
            expected_size: Some(payload.len() as u64),
            expected_sha256: Some(computed),
            expected_md5: None,
            detection: jd_download::providers::Detection::from_kind(
                jd_download::providers::DetectionKind::PageChallenge,
            ),
            retry_after_ms: None,
            ttl_ms: Some(300_000),
        },
        jd_download::attention::now_ms(),
    )
    .unwrap();

    let bad = cli(
        state.path(),
        &["attention", "complete", "job:1", src_bad.to_str().unwrap()],
    )
    .unwrap();
    assert!(!bad.status.success());
    assert!(!dst.exists());
    assert!(part.exists());

    let ok = cli(
        state.path(),
        &[
            "attention",
            "complete",
            "job:1",
            src_good.to_str().unwrap(),
            "--json",
        ],
    )
    .unwrap();
    assert!(
        ok.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&ok.stdout),
        String::from_utf8_lossy(&ok.stderr)
    );
    let parsed: Value = serde_json::from_slice(&ok.stdout).unwrap();
    assert_eq!(parsed["verification"], "digest_verified");
    assert_eq!(parsed["digest_algorithm"], "sha256");
    assert_eq!(std::fs::read(&dst).unwrap(), payload);
    assert_eq!(std::fs::read(&src_good).unwrap(), payload);
    assert!(!part.exists());

    let repeat = cli(
        state.path(),
        &["attention", "complete", "job:1", src_good.to_str().unwrap()],
    )
    .unwrap();
    assert!(!repeat.status.success());

    let list = cli(state.path(), &["attention", "--include-resolved", "--json"]).unwrap();
    let list_json: Value = serde_json::from_slice(&list.stdout).unwrap();
    assert_eq!(list_json["items"][0]["workflow"], "manually_completed");
    assert_eq!(
        list_json["items"][0]["manual_import"]["verification"],
        "digest_verified"
    );
}

#[test]
fn manual_completion_without_digest_requires_confirmation_and_marks_manually_confirmed() {
    let state = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let dst = work.path().join("manual.bin");
    let src = work.path().join("browser_manual.bin");
    let payload = b"unhashed-browser-file";
    std::fs::write(&src, payload).unwrap();

    let add = cli(
        state.path(),
        &[
            "add",
            "http://127.0.0.1:9/manual.bin",
            "--output",
            dst.to_str().unwrap(),
        ],
    )
    .unwrap();
    assert!(add.status.success());

    let unconfirmed = cli(
        state.path(),
        &["attention", "complete", "1", src.to_str().unwrap()],
    )
    .unwrap();
    assert!(!unconfirmed.status.success());
    assert!(!dst.exists());

    let confirmed = cli(
        state.path(),
        &[
            "attention",
            "complete",
            "1",
            src.to_str().unwrap(),
            "--confirm",
            "--json",
        ],
    )
    .unwrap();
    assert!(
        confirmed.status.success(),
        "{}",
        String::from_utf8_lossy(&confirmed.stderr)
    );
    let parsed: Value = serde_json::from_slice(&confirmed.stdout).unwrap();
    assert_eq!(parsed["verification"], "manually_confirmed");
    assert_eq!(std::fs::read(&dst).unwrap(), payload);
    assert_eq!(std::fs::read(&src).unwrap(), payload);
}
