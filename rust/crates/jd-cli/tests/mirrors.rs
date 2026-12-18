use jd_download::mirrors::{HashKind, MirrorHash, MirrorStore, Registration, SourceIdentity};
use std::{
    fs,
    io::{self, Read, Write},
    net::TcpListener,
    path::Path,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

fn sha256_hex(bytes: &[u8]) -> io::Result<String> {
    let mut tmp = tempfile::NamedTempFile::new()?;
    tmp.write_all(bytes)?;
    tmp.flush()?;
    jd_download::mirrors::hash_file(tmp.path(), HashKind::Sha256)
}

#[derive(Clone)]
enum MockReply {
    Ok(Vec<u8>),
    Status(u16, &'static str),
}

struct MockServer {
    url: String,
    hits: Arc<AtomicUsize>,
}

impl MockServer {
    fn start(path: &str, reply: MockReply) -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_bg = Arc::clone(&hits);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                hits_bg.fetch_add(1, Ordering::SeqCst);
                let is_head = buf.starts_with(b"HEAD ");
                match &reply {
                    MockReply::Ok(body) => {
                        let header = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(header.as_bytes());
                        if !is_head {
                            let _ = stream.write_all(body);
                        }
                    }
                    MockReply::Status(code, reason) => {
                        let header = format!(
                            "HTTP/1.1 {code} {reason}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        );
                        let _ = stream.write_all(header.as_bytes());
                    }
                }
                let _ = stream.flush();
            }
        });
        Ok(Self {
            url: format!("http://{addr}{path}"),
            hits,
        })
    }

    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }
}

fn cli(state: &Path, args: &[&str]) -> io::Result<std::process::Output> {
    Command::new(env!("CARGO_BIN_EXE_jd-cli"))
        .arg("--state")
        .arg(state)
        .args(args)
        .output()
}

async fn seed_active_pair(
    store: &MirrorStore,
    output: &Path,
    filename: &str,
    payload: &[u8],
    urls: [&str; 2],
    now: u64,
) -> Result<(), Box<dyn std::error::Error>> {
    let hash = MirrorHash::new(HashKind::Sha256, &sha256_hex(payload)?)?;
    let mut group_id = None;
    for (idx, url) in urls.into_iter().enumerate() {
        let (gid, _) = store
            .register(
                &Registration {
                    job: None,
                    target_output: output.to_path_buf(),
                    source: SourceIdentity {
                        url: url.to_owned(),
                        package: None,
                        filename: filename.to_owned(),
                        verified_size: Some(payload.len() as u64),
                        unverified_size: None,
                        hash: Some(hash.clone()),
                        provider_mirror_id: None,
                        provider_flagged: false,
                    },
                    user_priority: 0,
                    manual_group: None,
                },
                now + idx as u64,
            )
            .await?;
        group_id = Some(gid);
    }
    if let Some(gid) = group_id {
        let claimed = store.claim_next_for_group(gid, now + 10).await?;
        if claimed.is_none() {
            return Err("expected active claim".into());
        }
    }
    Ok(())
}

#[test]
fn fallback_across_corrupt_cooldown_and_unavailable_publishes_one_verified_file() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let out = dir.path().join("release.bin");
    let payload = b"authentic mirror payload bytes for e2e verification 0123456789";
    let corrupt = b"corrupted mirror payload bytes for e2e verification 0123456789";
    assert_eq!(payload.len(), corrupt.len());
    let sha = sha256_hex(payload).unwrap();
    let size = payload.len().to_string();

    let s_corrupt = MockServer::start("/m1.bin", MockReply::Ok(corrupt.to_vec())).unwrap();
    let s_cooldown =
        MockServer::start("/m2.bin", MockReply::Status(429, "Too Many Requests")).unwrap();
    let s_offline = MockServer::start("/m3.bin", MockReply::Status(404, "Not Found")).unwrap();
    let s_good = MockServer::start("/m4.bin", MockReply::Ok(payload.to_vec())).unwrap();
    let s_backup = MockServer::start("/m5.bin", MockReply::Ok(payload.to_vec())).unwrap();

    let out_s = out.to_str().unwrap();
    for (url, prio) in [
        (&s_corrupt.url, "50"),
        (&s_cooldown.url, "40"),
        (&s_offline.url, "30"),
        (&s_good.url, "20"),
        (&s_backup.url, "10"),
    ] {
        let res = cli(
            &state,
            &[
                "mirror",
                "add",
                url,
                "--output",
                out_s,
                "--sha256",
                &sha,
                "--size",
                &size,
                "--priority",
                prio,
            ],
        )
        .unwrap();
        assert!(
            res.status.success(),
            "{}",
            String::from_utf8_lossy(&res.stderr)
        );
    }

    let alias = cli(
        &state,
        &[
            "mirror",
            "add",
            &s_good.url,
            "--output",
            out_s,
            "--sha256",
            &sha,
            "--size",
            &size,
        ],
    )
    .unwrap();
    assert!(!alias.status.success());

    let run = cli(&state, &["start", "--retries", "1"]).unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(fs::read(&out).unwrap(), payload);
    assert_eq!(s_backup.hits(), 0);
    assert!(s_good.hits() >= 1);

    let show = cli(&state, &["mirror", "show", "1", "--json"]).unwrap();
    assert!(show.status.success());
    let json: serde_json::Value = serde_json::from_slice(&show.stdout).unwrap();
    assert_eq!(json["winner"], 4);
    let members = json["members"].as_array().unwrap();
    assert_eq!(members[0]["state"], "integrity_mismatch");
    assert_eq!(members[1]["state"], "finished_mirror");
    assert_eq!(members[2]["state"], "unavailable");
    assert_eq!(members[3]["state"], "completed");
    assert_eq!(members[4]["state"], "finished_mirror");

    let history = cli(&state, &["mirror", "history", "1"]).unwrap();
    assert!(history.status.success());
    let hist_text = String::from_utf8_lossy(&history.stdout);
    assert!(hist_text.contains("integrity_mismatch"));
    assert!(hist_text.contains("cooldown"));
    assert!(hist_text.contains("unavailable"));
    assert!(hist_text.contains("completed"));
    assert!(hist_text.contains("finished_mirror"));
}

#[test]
fn same_name_and_size_with_different_content_is_never_auto_grouped() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let out = dir.path().join("same.bin");
    let body_a = b"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let body_b = b"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    assert_eq!(body_a.len(), body_b.len());
    let size = body_a.len().to_string();

    let sa = MockServer::start("/same.bin", MockReply::Ok(body_a.to_vec())).unwrap();
    let sb = MockServer::start("/same.bin", MockReply::Ok(body_b.to_vec())).unwrap();

    let r1 = cli(
        &state,
        &[
            "mirror",
            "add",
            &sa.url,
            "--output",
            out.to_str().unwrap(),
            "--size",
            &size,
        ],
    )
    .unwrap();
    assert!(r1.status.success());

    let r2 = cli(
        &state,
        &[
            "mirror",
            "add",
            &sb.url,
            "--output",
            out.to_str().unwrap(),
            "--size",
            &size,
        ],
    )
    .unwrap();
    assert!(!r2.status.success());
    let err = String::from_utf8_lossy(&r2.stderr);
    assert!(err.contains("insufficient verified identity"));
}

#[test]
fn crash_recovery_requeues_unfinished_and_adopts_verified_output_without_redownload() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    fs::create_dir_all(&state).unwrap();
    let db = state.join("mirrors.db");
    let out_unfinished = dir.path().join("unfinished.bin");
    let out_done = dir.path().join("done.bin");
    let payload_unfin = b"crash recovery unfinished mirror payload";
    let payload_done = b"crash recovery already-published mirror payload";

    let s1 = MockServer::start("/c1.bin", MockReply::Ok(payload_unfin.to_vec())).unwrap();
    let s2 = MockServer::start("/c2.bin", MockReply::Ok(payload_unfin.to_vec())).unwrap();
    let s3 = MockServer::start("/d1.bin", MockReply::Ok(payload_done.to_vec())).unwrap();
    let s4 = MockServer::start("/d2.bin", MockReply::Ok(payload_done.to_vec())).unwrap();

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let store = MirrorStore::open(&db).await.unwrap();
        seed_active_pair(
            &store,
            &out_unfinished,
            "unfinished.bin",
            payload_unfin,
            [&s1.url, &s2.url],
            1,
        )
        .await
        .unwrap();
        seed_active_pair(
            &store,
            &out_done,
            "done.bin",
            payload_done,
            [&s3.url, &s4.url],
            20,
        )
        .await
        .unwrap();
    });

    fs::write(&out_done, payload_done).unwrap();

    let run = cli(&state, &["start"]).unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(fs::read(&out_unfinished).unwrap(), payload_unfin);
    assert_eq!(fs::read(&out_done).unwrap(), payload_done);
    assert_eq!(s3.hits(), 0);
    assert_eq!(s4.hits(), 0);
    assert_eq!(s1.hits() + s2.hits(), 1);
}

#[test]
fn explicit_pause_and_cancel_prevent_dispatch() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let out = dir.path().join("stopped.bin");
    let payload = b"never downloaded because user paused or cancelled";
    let sha = sha256_hex(payload).unwrap();

    let s1 = MockServer::start("/p1.bin", MockReply::Ok(payload.to_vec())).unwrap();
    let s2 = MockServer::start("/p2.bin", MockReply::Ok(payload.to_vec())).unwrap();

    assert!(
        cli(
            &state,
            &[
                "mirror",
                "add",
                &s1.url,
                "--output",
                out.to_str().unwrap(),
                "--sha256",
                &sha,
            ]
        )
        .unwrap()
        .status
        .success()
    );
    assert!(
        cli(
            &state,
            &[
                "mirror",
                "add",
                &s2.url,
                "--output",
                out.to_str().unwrap(),
                "--sha256",
                &sha,
            ]
        )
        .unwrap()
        .status
        .success()
    );
    assert!(
        cli(&state, &["mirror", "pause", "1"])
            .unwrap()
            .status
            .success()
    );
    assert!(
        cli(&state, &["mirror", "cancel", "2"])
            .unwrap()
            .status
            .success()
    );

    let run = cli(&state, &["start"]).unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(!out.exists());
    assert_eq!(s1.hits(), 0);
    assert_eq!(s2.hits(), 0);
}

#[test]
fn mirror_member_ids_do_not_hide_catalog_jobs_with_the_same_number() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let plain = b"ordinary queued payload".to_vec();
    let mirrored = b"mirror group payload".to_vec();
    let sha = sha256_hex(&mirrored).unwrap();
    let s_plain = MockServer::start("/plain.bin", MockReply::Ok(plain.clone())).unwrap();
    let s_mirror = MockServer::start("/mirror.bin", MockReply::Ok(mirrored.clone())).unwrap();
    let plain_out = dir.path().join("plain.bin");
    let mirror_out = dir.path().join("mirror.bin");
    let added = cli(
        &state,
        &["add", &s_plain.url, "--output", plain_out.to_str().unwrap()],
    )
    .unwrap();
    assert!(String::from_utf8_lossy(&added.stdout).starts_with("1 "));
    let registered = cli(
        &state,
        &[
            "mirror",
            "add",
            &s_mirror.url,
            "--output",
            mirror_out.to_str().unwrap(),
            "--sha256",
            &sha,
        ],
    )
    .unwrap();
    assert!(String::from_utf8_lossy(&registered.stdout).contains("job=1 "));
    let started = cli(&state, &["start"]).unwrap();
    assert!(
        started.status.success(),
        "{}",
        String::from_utf8_lossy(&started.stderr)
    );
    assert_eq!(fs::read(&plain_out).unwrap(), plain);
    assert_eq!(fs::read(&mirror_out).unwrap(), mirrored);
}

#[test]
fn daemon_downloads_a_mirror_group_registered_while_idle() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    fs::create_dir_all(&state).unwrap();
    fs::write(
        state.join("desktop-settings.json"),
        r#"{"version":4,"light":false,"jobs":1,"per_host":1,"connections":1,"directory":""}"#,
    )
    .unwrap();
    let payload = b"mirror registered while the daemon idles".to_vec();
    let sha = sha256_hex(&payload).unwrap();
    let server = MockServer::start("/m.bin", MockReply::Ok(payload.clone())).unwrap();
    let out = dir.path().join("m.bin");
    let mut daemon = Command::new(env!("CARGO_BIN_EXE_jd-cli"))
        .arg("--state")
        .arg(&state)
        .arg("daemon")
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let added = cli(
        &state,
        &[
            "mirror",
            "add",
            &server.url,
            "--output",
            out.to_str().unwrap(),
            "--sha256",
            &sha,
        ],
    )
    .unwrap();
    assert!(added.status.success(), "{added:?}");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !out.is_file() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let stopped = cli(&state, &["daemon-stop"]).unwrap();
    assert!(stopped.status.success());
    let _ = daemon.wait();
    assert_eq!(fs::read(&out).unwrap(), payload);
}
