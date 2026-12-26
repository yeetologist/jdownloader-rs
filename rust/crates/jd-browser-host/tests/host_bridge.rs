use jd_browser_host::{
    allowlist::{Allowlist, DEFAULT_FIREFOX_EXTENSION_ID, extract_browser_caller},
    bridge::{Bridge, BridgeConfig},
    protocol::{
        Capability, ControlAction, ErrorCode, FrameError, Intent, MAX_INBOUND_BYTES,
        PROTOCOL_VERSION, RequestEnvelope, RequestOp, ResponseEnvelope, ResponsePayload,
        SubmittedLink, Target, TransferHandoff, read_frame, write_frame,
    },
    serve_stream,
    templates::{
        BrowserTarget, render_chromium_manifest, render_firefox_manifest, user_manifest_paths,
    },
    validate,
};
use std::{
    error::Error,
    io::{self, Cursor, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

type TestResult = Result<(), Box<dyn Error>>;

const TEST_BRAVE_ORIGIN: &str = "chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/";

fn host_binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_jd-browser-host"))
}

fn cli_binary() -> Result<PathBuf, Box<dyn Error>> {
    let host = host_binary();
    let dir = host
        .parent()
        .ok_or_else(|| io::Error::other("missing host binary directory"))?;
    let name = if cfg!(windows) {
        "jd-cli.exe"
    } else {
        "jd-cli"
    };
    let candidate = dir.join(name);
    if candidate.is_file() {
        return Ok(candidate);
    }
    let parent_candidate = dir
        .parent()
        .map(|p| p.join(name))
        .ok_or_else(|| io::Error::other("missing target directory"))?;
    if parent_candidate.is_file() {
        return Ok(parent_candidate);
    }
    Err(io::Error::other("jd-cli binary not found in target directory").into())
}

fn encode_raw_frame(payload: &[u8]) -> Result<Vec<u8>, Box<dyn Error>> {
    let len = u32::try_from(payload.len())?;
    let mut out = Vec::with_capacity(4 + payload.len());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

fn decode_response_frames(bytes: &[u8]) -> Result<Vec<ResponseEnvelope>, Box<dyn Error>> {
    let mut cursor = Cursor::new(bytes);
    let mut responses = Vec::new();
    loop {
        let mut header = [0_u8; 4];
        match cursor.read_exact(&mut header) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => break,
            Err(error) => return Err(error.into()),
        }
        let len = usize::try_from(u32::from_le_bytes(header))?;
        let mut body = vec![0_u8; len];
        cursor.read_exact(&mut body)?;
        responses.push(serde_json::from_slice(&body)?);
    }
    Ok(responses)
}

fn run_host_session(
    state_dir: &Path,
    cli: &Path,
    caller_args: &[&str],
    requests: &[RequestEnvelope],
) -> Result<(bool, Vec<ResponseEnvelope>, String), Box<dyn Error>> {
    let mut stdin_bytes = Vec::new();
    for req in requests {
        let json = serde_json::to_vec(req)?;
        stdin_bytes.extend_from_slice(&encode_raw_frame(&json)?);
    }
    let mut cmd = Command::new(host_binary());
    cmd.arg("--state").arg(state_dir).arg("--cli").arg(cli);
    for arg in caller_args {
        cmd.arg(arg);
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(&stdin_bytes)?;
    }
    let output = child.wait_with_output()?;
    let responses = decode_response_frames(&output.stdout)?;
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    Ok((output.status.success(), responses, stderr))
}

fn link(url: &str, filename: Option<&str>) -> SubmittedLink {
    SubmittedLink {
        url: url.to_owned(),
        filename: filename.map(str::to_owned),
        description: None,
        media_hint: None,
    }
}

#[test]
fn framing_rejects_empty_oversized_truncated_and_unknown_fields() -> TestResult {
    let mut empty = Cursor::new(0_u32.to_le_bytes());
    assert!(matches!(read_frame(&mut empty), Err(FrameError::Empty)));

    let oversized_len = u32::try_from(MAX_INBOUND_BYTES + 1)?;
    let mut oversized = Cursor::new(oversized_len.to_le_bytes());
    assert!(matches!(
        read_frame(&mut oversized),
        Err(FrameError::Oversized { .. })
    ));

    let mut truncated = Cursor::new([10_u8, 0, 0, 0, b'{', b'}']);
    assert!(matches!(
        read_frame(&mut truncated),
        Err(FrameError::Truncated)
    ));

    let unknown_field = encode_raw_frame(
        br#"{"version":1,"id":"req-1","request":{"op":"ping"},"cookies":"secret=1"}"#,
    )?;
    let mut cursor = Cursor::new(unknown_field);
    assert!(matches!(read_frame(&mut cursor), Err(FrameError::Json(_))));

    let mut out = Vec::new();
    let response = ResponseEnvelope::err("r1".to_owned(), ErrorCode::InvalidRequest, "bad");
    write_frame(&mut out, &response)?;
    assert_eq!(decode_response_frames(&out)?, vec![response]);
    Ok(())
}

#[test]
fn allowlist_enforces_strict_chromium_and_firefox_identities() -> TestResult {
    let mut list = Allowlist::new();
    assert!(
        list.verify_caller(Some(DEFAULT_FIREFOX_EXTENSION_ID))
            .is_ok()
    );
    assert!(list.verify_caller(None).is_err());
    assert!(list.verify_caller(Some(TEST_BRAVE_ORIGIN)).is_err());

    assert!(list.add_chromium_origin("chrome-extension://*/").is_err());
    assert!(
        list.add_chromium_origin("chrome-extension://zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz/")
            .is_err()
    );
    assert!(list.add_chromium_origin("https://example.test/").is_err());
    assert!(list.add_firefox_extension("*").is_err());
    assert!(list.add_firefox_extension("no-at-sign").is_err());

    list.add_chromium_origin(TEST_BRAVE_ORIGIN)?;
    list.add_firefox_extension("{12345678-1234-1234-1234-1234567890ab}")?;
    assert!(list.verify_caller(Some(TEST_BRAVE_ORIGIN)).is_ok());
    assert!(
        list.verify_caller(Some("{12345678-1234-1234-1234-1234567890ab}"))
            .is_ok()
    );

    assert_eq!(
        extract_browser_caller(&[TEST_BRAVE_ORIGIN.to_owned()]),
        Some(TEST_BRAVE_ORIGIN.to_owned())
    );
    assert_eq!(
        extract_browser_caller(&[
            "/path/to/manifest.json".to_owned(),
            DEFAULT_FIREFOX_EXTENSION_ID.to_owned()
        ]),
        Some(DEFAULT_FIREFOX_EXTENSION_ID.to_owned())
    );

    let dir = tempfile::tempdir()?;
    let file = dir.path().join("allowlist.json");
    std::fs::write(
        &file,
        format!(
            r#"{{"chromium_origins":["{TEST_BRAVE_ORIGIN}"],"firefox_extensions":["{DEFAULT_FIREFOX_EXTENSION_ID}"]}}"#
        ),
    )?;
    let loaded = Allowlist::load_file(&file)?;
    assert!(loaded.verify_caller(Some(TEST_BRAVE_ORIGIN)).is_ok());
    assert!(
        loaded
            .verify_caller(Some(DEFAULT_FIREFOX_EXTENSION_ID))
            .is_ok()
    );
    Ok(())
}

#[test]
fn validation_rejects_unsafe_urls_paths_and_cleans_package_names() -> TestResult {
    assert!(validate::http_url("https://example.test/archive.zip").is_ok());
    assert!(validate::http_url("http://127.0.0.1:8080/file.bin").is_ok());
    assert!(validate::http_url("javascript:alert(1)").is_err());
    assert!(validate::http_url("file:///etc/passwd").is_err());
    assert!(validate::http_url("data:text/plain;base64,QQ==").is_err());
    assert!(validate::http_url("https://user:pass@example.test/file.bin").is_err());
    assert!(validate::http_url("https://example.test/file.bin\nrm -rf /").is_err());

    assert_eq!(
        validate::cleanup_package_name("Ubuntu ISO - example.org")?,
        "Ubuntu ISO"
    );
    assert_eq!(validate::cleanup_package_name("My Package")?, "My Package");
    assert!(validate::cleanup_package_name("../escape").is_err());
    assert!(validate::cleanup_package_name("dir/sub").is_err());

    assert_eq!(validate::filename("video.mp4")?, "video.mp4");
    assert!(validate::filename("../evil.sh").is_err());
    assert!(validate::filename("a\\b.bin").is_err());

    assert_eq!(validate::selection("all")?, "all");
    assert_eq!(validate::selection("1,3-5")?, "1,3-5");
    assert!(validate::selection("5-2").is_err());
    assert!(validate::selection("1; rm -rf /").is_err());
    Ok(())
}

#[test]
fn templates_render_valid_chromium_and_firefox_manifests() -> TestResult {
    assert!(render_chromium_manifest("/usr/local/bin/jd-browser-host", &[]).is_err());
    let chromium = render_chromium_manifest(
        "/usr/local/bin/jd-browser-host",
        &[TEST_BRAVE_ORIGIN.to_owned()],
    )?;
    let parsed_c: serde_json::Value = serde_json::from_str(&chromium)?;
    assert_eq!(parsed_c["name"], "com.jdownloader_rs.companion");
    assert_eq!(parsed_c["type"], "stdio");
    assert_eq!(parsed_c["allowed_origins"][0], TEST_BRAVE_ORIGIN);

    let firefox = render_firefox_manifest("/usr/local/bin/jd-browser-host", &[])?;
    let parsed_f: serde_json::Value = serde_json::from_str(&firefox)?;
    assert_eq!(
        parsed_f["allowed_extensions"][0],
        DEFAULT_FIREFOX_EXTENSION_ID
    );

    let (linux_brave, _, _) = user_manifest_paths(BrowserTarget::Brave);
    assert!(linux_brave.contains("Brave-Browser"));
    let (linux_ff, _, _) = user_manifest_paths(BrowserTarget::Firefox);
    assert!(linux_ff.contains(".mozilla/native-messaging-hosts"));
    Ok(())
}

#[test]
fn host_rejects_unauthorized_caller_before_reading_frames() -> TestResult {
    let dir = tempfile::tempdir()?;
    let cli = cli_binary()?;
    let (ok, responses, stderr) = run_host_session(
        dir.path(),
        &cli,
        &["chrome-extension://bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb/"],
        &[RequestEnvelope {
            version: PROTOCOL_VERSION,
            id: "ping-1".to_owned(),
            request: RequestOp::Ping,
        }],
    )?;
    assert!(!ok);
    assert_eq!(responses.len(), 0);
    assert!(stderr.contains("not allowlisted"));
    Ok(())
}

#[test]
fn real_framed_round_trip_linkgrabber_and_media_intent() -> TestResult {
    let dir = tempfile::tempdir()?;
    let cli = cli_binary()?;
    let requests = vec![
        RequestEnvelope {
            version: PROTOCOL_VERSION,
            id: "1-ping".to_owned(),
            request: RequestOp::Ping,
        },
        RequestEnvelope {
            version: PROTOCOL_VERSION,
            id: "2-grab".to_owned(),
            request: RequestOp::SubmitLinks {
                items: vec![
                    link("https://example.test/files/alpha.bin", None),
                    link("https://example.test/files/alpha.bin", None),
                    link("javascript:alert(1)", None),
                ],
                intent: Intent::Download,
                target: Target::Linkgrabber,
                package: Some("Releases - example.org".to_owned()),
                page_url: Some("https://example.test/index.html".to_owned()),
                handoff: None,
                attention_id: None,
                job_id: None,
            },
        },
        RequestEnvelope {
            version: PROTOCOL_VERSION,
            id: "3-media-grab".to_owned(),
            request: RequestOp::SubmitLinks {
                items: vec![link("https://media.example.test/watch/clip.mp4", None)],
                intent: Intent::Media,
                target: Target::Linkgrabber,
                package: None,
                page_url: None,
                handoff: None,
                attention_id: None,
                job_id: None,
            },
        },
        submit_req(
            "4-media-queue",
            vec![link("https://media.example.test/watch/clip.mp4", None)],
            Intent::Media,
            Target::Queue,
            None,
            None,
        ),
        RequestEnvelope {
            version: PROTOCOL_VERSION,
            id: "5-remove".to_owned(),
            request: RequestOp::Control {
                command: ControlAction::RemoveLinks {
                    selection: "1".to_owned(),
                },
            },
        },
    ];
    let (ok, responses, stderr) = run_host_session(
        dir.path(),
        &cli,
        &["--allow-origin", TEST_BRAVE_ORIGIN, TEST_BRAVE_ORIGIN],
        &requests,
    )?;
    assert!(ok, "stderr: {stderr}");
    assert_eq!(responses.len(), requests.len());
    assert!(matches!(
        &responses[0].payload,
        ResponsePayload::Pong { capabilities, .. }
            if capabilities.supported.contains(&Capability::Linkgrabber)
                && capabilities.supported.contains(&Capability::MediaPipeline)
                && capabilities.unavailable.is_empty()
    ));
    assert!(matches!(
        &responses[1].payload,
        ResponsePayload::Submitted(out)
            if out.accepted
                && out.accepted_count == 1
                && out.duplicate_count == 1
                && out.rejected.len() == 1
                && out.package.as_deref() == Some("Releases")
    ));
    assert!(matches!(
        &responses[2].payload,
        ResponsePayload::Submitted(out) if out.accepted && out.intent == Intent::Media && out.notice.is_some()
    ));
    assert!(matches!(
        &responses[3].payload,
        ResponsePayload::Error {
            code: ErrorCode::CapabilityUnavailable,
            ..
        }
    ));
    assert!(responses[4].ok);
    Ok(())
}

fn handoff_req(
    id: &str,
    url: &str,
    name: &str,
    download_id: u64,
    confirmed: bool,
) -> RequestEnvelope {
    RequestEnvelope {
        version: PROTOCOL_VERSION,
        id: id.to_owned(),
        request: RequestOp::SubmitLinks {
            items: vec![link(url, Some(name))],
            intent: Intent::Download,
            target: Target::Queue,
            package: None,
            page_url: None,
            attention_id: None,
            job_id: None,
            handoff: Some(TransferHandoff {
                browser_download_id: download_id,
                confirmed,
                filename: Some(name.to_owned()),
                mime: None,
                file_size: Some(1024),
            }),
        },
    }
}

#[test]
fn real_framed_round_trip_queue_handoff_and_controls() -> TestResult {
    let dir = tempfile::tempdir()?;
    let cli = cli_binary()?;
    let requests = vec![
        handoff_req(
            "1-unconfirmed",
            "https://example.test/files/direct.bin",
            "direct.bin",
            42,
            false,
        ),
        handoff_req(
            "2-confirmed",
            "https://example.test/files/direct.bin",
            "direct.bin",
            42,
            true,
        ),
        handoff_req(
            "3-query-rejected",
            "https://example.test/files/signed.bin?token=1",
            "signed.bin",
            43,
            true,
        ),
        RequestEnvelope {
            version: PROTOCOL_VERSION,
            id: "4-status".to_owned(),
            request: RequestOp::Status,
        },
        RequestEnvelope {
            version: PROTOCOL_VERSION,
            id: "5-pause".to_owned(),
            request: RequestOp::Control {
                command: ControlAction::Pause { job_id: 1 },
            },
        },
        RequestEnvelope {
            version: PROTOCOL_VERSION,
            id: "6-resume".to_owned(),
            request: RequestOp::Control {
                command: ControlAction::Resume { job_id: 1 },
            },
        },
        RequestEnvelope {
            version: PROTOCOL_VERSION,
            id: "7-cancel".to_owned(),
            request: RequestOp::Control {
                command: ControlAction::Cancel { job_id: 1 },
            },
        },
    ];
    let (ok, responses, stderr) = run_host_session(
        dir.path(),
        &cli,
        &["/path/to/manifest.json", DEFAULT_FIREFOX_EXTENSION_ID],
        &requests,
    )?;
    assert!(ok, "stderr: {stderr}");
    assert_eq!(responses.len(), requests.len());
    assert!(matches!(
        &responses[0].payload,
        ResponsePayload::Error {
            code: ErrorCode::HandoffUnconfirmed,
            ..
        }
    ));
    assert!(matches!(
        &responses[1].payload,
        ResponsePayload::Submitted(out)
            if out.accepted && out.accepted_count == 1 && out.handoff_download_id == Some(42)
    ));
    assert!(matches!(
        &responses[2].payload,
        ResponsePayload::Submitted(out)
            if !out.accepted && out.rejected.len() == 1 && out.handoff_download_id == Some(43)
    ));
    assert!(matches!(
        &responses[3].payload,
        ResponsePayload::Status(report)
            if report.daemon_state == "stopped" && report.jobs.len() == 1 && report.jobs[0].id == 1
    ));
    assert!(responses[4].ok);
    assert!(responses[5].ok);
    assert!(responses[6].ok);
    Ok(())
}

#[test]
fn missing_cli_returns_host_unavailable_and_stream_handles_oversized_frame() -> TestResult {
    let dir = tempfile::tempdir()?;
    let bridge = Bridge::new(BridgeConfig::new(
        dir.path().join("nonexistent-jd-cli"),
        dir.path().to_path_buf(),
    ));
    let response = bridge.handle(RequestEnvelope {
        version: PROTOCOL_VERSION,
        id: "status-missing".to_owned(),
        request: RequestOp::Status,
    });
    assert!(!response.ok);
    assert!(matches!(
        response.payload,
        ResponsePayload::Error {
            code: ErrorCode::HostUnavailable,
            ..
        }
    ));

    let oversized_len = u32::try_from(MAX_INBOUND_BYTES + 10)?;
    let mut reader = Cursor::new(oversized_len.to_le_bytes());
    let mut writer = Vec::new();
    let result = serve_stream(&mut reader, &mut writer, &bridge);
    assert!(matches!(result, Err(FrameError::Oversized { .. })));
    let responses = decode_response_frames(&writer)?;
    assert_eq!(responses.len(), 1);
    assert!(!responses[0].ok);
    Ok(())
}

fn generated_media(dir: &Path) -> Option<u16> {
    let status = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=1:size=160x120:rate=10",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-hls_time",
            "1",
            "-hls_list_size",
            "0",
            "-hls_segment_filename",
        ])
        .arg(dir.join("seg_%03d.ts"))
        .arg(dir.join("index.m3u8"))
        .status()
        .ok()?;
    if !status.success() {
        return None;
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0").ok()?;
    let port = listener.local_addr().ok()?.port();
    let root = dir.to_path_buf();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut buf = [0u8; 2048];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).into_owned();
            let rel = req
                .split_whitespace()
                .nth(1)
                .unwrap_or("/")
                .trim_start_matches('/')
                .to_owned();
            let reply = std::fs::read(root.join(&rel)).map_or_else(
                |_| b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_vec(),
                |bytes| {
                    let ct = if Path::new(&rel)
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("m3u8"))
                    {
                        "application/vnd.apple.mpegurl"
                    } else {
                        "video/mp2t"
                    };
                    let mut out = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        bytes.len()
                    )
                    .into_bytes();
                    if !req.starts_with("HEAD ") {
                        out.extend(bytes);
                    }
                    out
                },
            );
            let _ = stream.write_all(&reply);
        }
    });
    Some(port)
}

#[test]
fn media_intent_queues_through_the_media_pipeline_into_the_default_directory() -> TestResult {
    let dir = tempfile::tempdir()?;
    let cli = cli_binary()?;
    let media = dir.path().join("media");
    std::fs::create_dir_all(&media)?;
    let Some(port) = generated_media(&media) else {
        return Ok(());
    };
    let state = dir.path().join("state");
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(&state)?;
    std::fs::create_dir_all(&downloads)?;
    let request = |id: &str| RequestEnvelope {
        version: PROTOCOL_VERSION,
        id: id.to_owned(),
        request: RequestOp::SubmitLinks {
            items: vec![link(&format!("http://127.0.0.1:{port}/index.m3u8"), None)],
            intent: Intent::Media,
            target: Target::Queue,
            package: None,
            page_url: None,
            handoff: None,
            attention_id: None,
            job_id: None,
        },
    };
    let (ok, responses, stderr) = run_host_session(
        &state,
        &cli,
        &["--allow-origin", TEST_BRAVE_ORIGIN, TEST_BRAVE_ORIGIN],
        &[request("1-no-dir")],
    )?;
    assert!(ok, "stderr: {stderr}");
    assert!(matches!(
        &responses[0].payload,
        ResponsePayload::Error {
            code: ErrorCode::CapabilityUnavailable,
            ..
        }
    ));
    std::fs::write(
        state.join("desktop-settings.json"),
        serde_json::json!({"version": 4, "directory": downloads}).to_string(),
    )?;
    let (ok, responses, stderr) = run_host_session(
        &state,
        &cli,
        &["--allow-origin", TEST_BRAVE_ORIGIN, TEST_BRAVE_ORIGIN],
        &[request("2-queue")],
    )?;
    assert!(ok, "stderr: {stderr}");
    assert!(
        matches!(
            &responses[0].payload,
            ResponsePayload::Submitted(out) if out.accepted && out.accepted_count == 1
        ),
        "{:?}",
        responses[0]
    );
    let listed = Command::new(&cli)
        .arg("--state")
        .arg(&state)
        .args(["media", "list"])
        .output()?;
    assert!(
        String::from_utf8_lossy(&listed.stdout).contains("index"),
        "{listed:?}"
    );
    Ok(())
}

#[test]
fn framed_native_aliases_reuse_inbox_without_network() -> TestResult {
    let cli = cli_binary()?;
    let temp = tempfile::tempdir()?;
    let state = temp.path().join("state");
    let items = [
        (
            "https://katfile.com/kffile000001",
            "https://katfile.biz/kffile000001",
        ),
        (
            "https://uploadrar.com/urfile000001",
            "https://uploadrar.net/urfile000001",
        ),
        (
            "https://lulu.st/lufile000001",
            "https://lulustream.com/d/lufile000001",
        ),
        (
            "https://rapidgator.net/file/11111111111111111111111111111111",
            "https://rg.to/file/11111111111111111111111111111111",
        ),
        (
            "https://drive.google.com/file/d/SynthDriveFile01/view",
            "https://drive.google.com/uc?id=SynthDriveFile01",
        ),
        (
            "https://mediafire.com/file/synthfile000001",
            "https://www.mediafire.com/file/synthfile000001/file",
        ),
        (
            "https://k2s.cc/file/aaa1111111111",
            "https://keep2share.cc/file/aaa1111111111",
        ),
        (
            "https://turbobit.net/AbCdEf123456.html",
            "https://turbobit.ru/AbCdEf123456.html",
        ),
        (
            "https://streamcash.to/watch/AbCd123456",
            "https://www.streamcash.to/watch/AbCd123456",
        ),
        (
            "https://my3cloud.com/e/guard1234567",
            "https://my3cloud.com/d/guard1234567",
        ),
        (
            "https://kvs-demo.com/video/422/crypted-demo/",
            "https://www.kvs-demo.com/video/422/crypted-demo/",
        ),
    ];
    let req = |aliases: bool| RequestEnvelope {
        version: PROTOCOL_VERSION,
        id: format!("native-{aliases}"),
        request: RequestOp::SubmitLinks {
            target: Target::Linkgrabber,
            intent: Intent::Download,
            package: None,
            page_url: None,
            handoff: None,
            attention_id: None,
            job_id: None,
            items: items
                .iter()
                .map(|(a, b)| link(if aliases { b } else { a }, None))
                .collect(),
        },
    };
    let (success, results, stderr) = run_host_session(
        &state,
        &cli,
        &[DEFAULT_FIREFOX_EXTENSION_ID],
        &[req(false), req(true)],
    )?;
    assert!(success, "{stderr}");
    assert_eq!(results.len(), 2);
    for response in results {
        assert!(
            matches!(response.payload,ResponsePayload::Submitted(out) if out.rejected.is_empty() && out.accepted)
        );
    }
    let output = Command::new(cli)
        .arg("--state")
        .arg(&state)
        .args(["links", "--json"])
        .output()?;
    assert!(output.status.success());
    let json: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let rows = json["links"].as_array().ok_or("missing links")?;
    assert_eq!(rows.len(), items.len());
    assert!(
        rows.iter()
            .all(|r| r["route"]["backend"] == "native" && r["meta"].is_null())
    );
    Ok(())
}

fn submit_req(
    id: &str,
    items: Vec<SubmittedLink>,
    intent: Intent,
    target: Target,
    package: Option<String>,
    page_url: Option<String>,
) -> RequestEnvelope {
    RequestEnvelope {
        version: PROTOCOL_VERSION,
        id: id.to_owned(),
        request: RequestOp::SubmitLinks {
            items,
            intent,
            target,
            package,
            page_url,
            handoff: None,
            attention_id: None,
            job_id: None,
        },
    }
}

fn seed_attention_state(state: &Path, out: &Path, cli: &Path) -> TestResult {
    let add = Command::new(cli)
        .arg("--state")
        .arg(state)
        .args([
            "add",
            "http://127.0.0.1:9/challenge.bin",
            "--output",
            out.to_str().ok_or("utf8")?,
        ])
        .output()?;
    assert!(add.status.success());
    let payload = serde_json::json!({
        "version": 1,
        "items": [{
            "id": "job:1",
            "subject": {"scope": "job", "id": 1},
            "provider": "KatFile",
            "host": "127.0.0.1",
            "source_url": "http://127.0.0.1:9/challenge.bin",
            "filename": "challenge.bin",
            "detection": "turnstile",
            "restriction": "captcha",
            "workflow": "pending",
            "reason": "Cloudflare Turnstile challenge",
            "limitation": "Browser verification does not transfer authorization to Rust.",
            "created_ms": 1000,
            "updated_ms": 1000
        }]
    });
    std::fs::write(state.join("attention.json"), payload.to_string())?;
    Ok(())
}

fn env_req(id: &str, request: RequestOp) -> RequestEnvelope {
    RequestEnvelope {
        version: PROTOCOL_VERSION,
        id: id.to_owned(),
        request,
    }
}

#[test]
fn framed_attention_workflow_enforces_binding_confirmation_and_anti_replay() -> TestResult {
    let dir = tempfile::tempdir()?;
    let state = dir.path().join("state");
    let cli = cli_binary()?;
    seed_attention_state(&state, &dir.path().join("challenge.bin"), &cli)?;

    let requests = vec![
        env_req("att-1", RequestOp::AttentionList),
        env_req("att-1", RequestOp::AttentionList),
        env_req(
            "att-unconfirmed",
            RequestOp::AttentionNavigate {
                attention_id: "job:1".to_owned(),
                job_id: Some(1),
                confirmed: false,
            },
        ),
        env_req(
            "att-cross-job",
            RequestOp::AttentionNavigate {
                attention_id: "job:1".to_owned(),
                job_id: Some(99),
                confirmed: true,
            },
        ),
        env_req(
            "att-nav-ok",
            RequestOp::AttentionNavigate {
                attention_id: "job:1".to_owned(),
                job_id: Some(1),
                confirmed: true,
            },
        ),
        env_req(
            "att-retry-ok",
            RequestOp::AttentionRetry {
                attention_id: "job:1".to_owned(),
                job_id: Some(1),
                confirmed: true,
            },
        ),
    ];

    let (success, responses, stderr) =
        run_host_session(&state, &cli, &[DEFAULT_FIREFOX_EXTENSION_ID], &requests)?;
    assert!(success, "{stderr}");
    assert_eq!(responses.len(), 6);
    assert!(matches!(&responses[0].payload, ResponsePayload::Attention(rep) if rep.pending == 1));
    assert!(matches!(
        &responses[1].payload,
        ResponsePayload::Error {
            code: ErrorCode::ReplayDetected,
            ..
        }
    ));
    assert!(matches!(
        &responses[2].payload,
        ResponsePayload::Error {
            code: ErrorCode::HandoffUnconfirmed,
            ..
        }
    ));
    assert!(matches!(
        &responses[3].payload,
        ResponsePayload::Error {
            code: ErrorCode::CrossJobMismatch,
            ..
        }
    ));
    assert!(
        matches!(&responses[4].payload, ResponsePayload::Navigation(nav) if nav.attention_id == "job:1" && nav.job_id == Some(1))
    );
    assert!(matches!(&responses[5].payload, ResponsePayload::Controlled(ctrl) if ctrl.applied));
    Ok(())
}
