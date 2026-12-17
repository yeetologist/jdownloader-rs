use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::Arc,
    thread,
};
use tempfile::TempDir;

fn cli_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_jd-cli"))
}

fn run_cli(state: &Path, args: &[&str]) -> Option<Output> {
    Command::new(cli_bin())
        .arg("--state")
        .arg(state)
        .args(args)
        .output()
        .ok()
}

fn generate_mp4(out: &Path) {
    let status = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=1:size=320x240:rate=25",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=1",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(out)
        .status();
    assert!(status.as_ref().is_ok_and(std::process::ExitStatus::success));
}

fn spawn_file_server(body: Vec<u8>) -> Option<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").ok()?;
    let port = listener.local_addr().ok()?.port();
    let data = Arc::new(body);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let data = Arc::clone(&data);
            thread::spawn(move || {
                let mut s = stream;
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf);
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    data.len()
                );
                let _ = s.write_all(header.as_bytes());
                let _ = s.write_all(&data);
            });
        }
    });
    Some(port)
}

#[test]
fn cli_tools_status_doctor_and_missing_override() {
    let Some(tmp) = TempDir::new().ok() else {
        return;
    };
    let state = tmp.path().join("state");

    let tools_out = run_cli(&state, &["tools", "doctor", "--json"]);
    assert!(tools_out.as_ref().is_some_and(|o| o.status.success()));
    let tools_json: serde_json::Value =
        serde_json::from_slice(&tools_out.map_or_else(Vec::new, |o| o.stdout))
            .unwrap_or(serde_json::Value::Null);
    assert_eq!(tools_json["ytdlp"]["available"], serde_json::json!(true));
    assert_eq!(tools_json["ffmpeg"]["available"], serde_json::json!(true));
    assert_eq!(tools_json["ffprobe"]["available"], serde_json::json!(true));

    let missing_out = Command::new(cli_bin())
        .env("JD_YTDLP", "/nonexistent/missing-ytdlp")
        .arg("--state")
        .arg(&state)
        .args(["tools", "status", "--json"])
        .output();
    assert!(missing_out.as_ref().is_ok_and(|o| o.status.success()));
    let missing_json: serde_json::Value =
        serde_json::from_slice(&missing_out.map_or_else(|_| Vec::new(), |o| o.stdout))
            .unwrap_or(serde_json::Value::Null);
    assert_eq!(missing_json["ytdlp"]["available"], serde_json::json!(false));
}

#[test]
fn cli_media_inspect_add_start_probe_local_and_history() {
    let Some(tmp) = TempDir::new().ok() else {
        return;
    };
    let state = tmp.path().join("state");
    let out_dir = tmp.path().join("downloads");
    let src_mp4 = tmp.path().join("source.mp4");
    generate_mp4(&src_mp4);
    let Some(port) = spawn_file_server(fs::read(&src_mp4).unwrap_or_default()) else {
        return;
    };
    let url = format!("http://127.0.0.1:{port}/demo.mp4");
    let out_str = out_dir.to_string_lossy().into_owned();

    assert!(
        run_cli(&state, &["media", "inspect", &url, "--json"]).is_some_and(|o| o.status.success())
    );
    assert!(
        run_cli(&state, &["media", "formats", &url, "--json"]).is_some_and(|o| o.status.success())
    );
    assert!(
        run_cli(
            &state,
            &[
                "media",
                "add",
                &url,
                "--output-dir",
                &out_str,
                "--quality",
                "best",
                "--package",
                "MediaPkg",
                "--json"
            ],
        )
        .is_some_and(|o| o.status.success())
    );
    assert!(
        run_cli(
            &state,
            &[
                "media",
                "add",
                &url,
                "--output-dir",
                &out_str,
                "--quality",
                "best"
            ],
        )
        .is_some_and(|o| !o.status.success())
    );
    assert!(run_cli(&state, &["media", "list", "--json"]).is_some_and(|o| o.status.success()));

    let start = run_cli(&state, &["start"]);
    assert!(
        start.as_ref().is_some_and(|o| o.status.success()),
        "start failed: {:?}",
        start
            .as_ref()
            .map(|o| String::from_utf8_lossy(&o.stderr).into_owned())
    );
    let published = out_dir.join("demo.mp4");
    assert!(published.is_file());
    let pub_str = published.to_string_lossy().into_owned();
    let remuxed = tmp.path().join("remuxed.mkv");
    let remux_str = remuxed.to_string_lossy().into_owned();

    assert!(
        run_cli(&state, &["media", "probe", &pub_str, "--json"])
            .is_some_and(|o| o.status.success())
    );
    assert!(
        run_cli(
            &state,
            &[
                "media", "local", "remux", "--input", &pub_str, "--output", &remux_str
            ]
        )
        .is_some_and(|o| o.status.success())
    );
    assert!(remuxed.is_file());

    let history = run_cli(&state, &["history"]);
    assert!(history.as_ref().is_some_and(|o| o.status.success()));
    let hist_text = history.map_or_else(String::new, |o| {
        String::from_utf8_lossy(&o.stdout).into_owned()
    });
    assert!(hist_text.contains("Completed"));
}

fn generate_hls(dir: &Path) -> PathBuf {
    let playlist = dir.join("index.m3u8");
    let seg_pattern = dir.join("seg_%03d.ts");
    let status = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=320x240:rate=25",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-hls_time",
            "1",
            "-hls_list_size",
            "0",
            "-hls_segment_filename",
        ])
        .arg(&seg_pattern)
        .arg(&playlist)
        .status();
    assert!(status.as_ref().is_ok_and(std::process::ExitStatus::success));
    playlist
}

fn spawn_dir_server(root: PathBuf) -> Option<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").ok()?;
    let port = listener.local_addr().ok()?.port();
    let root = Arc::new(root);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let root = Arc::clone(&root);
            thread::spawn(move || {
                let mut s = stream;
                let mut buf = [0u8; 2048];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let raw_path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                let rel = raw_path.trim_start_matches('/');
                let file_path = root.join(rel);
                if let Ok(bytes) = fs::read(&file_path) {
                    let ct = if Path::new(rel)
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("m3u8"))
                    {
                        "application/vnd.apple.mpegurl"
                    } else if Path::new(rel)
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("ts"))
                    {
                        "video/mp2t"
                    } else {
                        "application/octet-stream"
                    };
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        bytes.len()
                    );
                    let _ = s.write_all(hdr.as_bytes());
                    let _ = s.write_all(&bytes);
                } else {
                    let _ = s.write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                }
            });
        }
    });
    Some(port)
}

fn spawn_throttled_server(body: Vec<u8>, chunk_delay_ms: u64) -> Option<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").ok()?;
    let port = listener.local_addr().ok()?.port();
    let data = Arc::new(body);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let data = Arc::clone(&data);
            thread::spawn(move || {
                let mut s = stream;
                let mut buf = [0u8; 2048];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let is_head = req.starts_with("HEAD ");
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                    data.len()
                );
                if s.write_all(hdr.as_bytes()).is_err() || is_head {
                    return;
                }
                for chunk in data.chunks(1024) {
                    if s.write_all(chunk).is_err() {
                        break;
                    }
                    if chunk_delay_ms > 0 {
                        thread::sleep(std::time::Duration::from_millis(chunk_delay_ms));
                    }
                }
            });
        }
    });
    Some(port)
}

#[test]
fn cli_media_hls_merge_verify_publish_and_collision() {
    let Some(tmp) = TempDir::new().ok() else {
        return;
    };
    let hls_dir = tmp.path().join("hls");
    assert!(fs::create_dir_all(&hls_dir).is_ok());
    let _ = generate_hls(&hls_dir);
    let Some(port) = spawn_dir_server(hls_dir) else {
        return;
    };
    let url = format!("http://127.0.0.1:{port}/index.m3u8");
    let state = tmp.path().join("state");
    let out_dir = tmp.path().join("out");
    let out_str = out_dir.to_string_lossy().into_owned();

    let inspect = run_cli(&state, &["media", "inspect", &url, "--json"]);
    assert!(inspect.as_ref().is_some_and(|o| o.status.success()));

    let added = run_cli(
        &state,
        &[
            "media",
            "add",
            &url,
            "--output-dir",
            &out_str,
            "--quality",
            "best",
            "--collision",
            "fail",
            "--json",
        ],
    );
    assert!(added.as_ref().is_some_and(|o| o.status.success()));

    let start = run_cli(&state, &["start"]);
    assert!(start.as_ref().is_some_and(|o| o.status.success()));

    let published: Vec<PathBuf> = fs::read_dir(&out_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    assert_eq!(published.len(), 1);
    let first_file = &published[0];
    let first_bytes = fs::read(first_file).unwrap_or_default();
    assert_ne!(first_bytes, [] as [u8; 0]);

    let probe = run_cli(
        &state,
        &["media", "probe", &first_file.to_string_lossy(), "--json"],
    );
    assert!(probe.as_ref().is_some_and(|o| o.status.success()));
    let probe_json: serde_json::Value =
        serde_json::from_slice(&probe.map_or_else(Vec::new, |o| o.stdout))
            .unwrap_or(serde_json::Value::Null);
    assert!(
        probe_json["streams"]
            .as_array()
            .is_some_and(|s| s.len() >= 2)
    );

    verify_collision_policies(tmp.path(), &url, &out_dir, first_file, &first_bytes);
}

#[test]
fn cli_media_pause_resume_restart_and_cancel_cleanup() {
    let Some(tmp) = TempDir::new().ok() else {
        return;
    };
    let state = tmp.path().join("state");
    let out_dir = tmp.path().join("out");
    let src_mp4 = tmp.path().join("slow.mp4");
    generate_mp4(&src_mp4);
    let bytes = fs::read(&src_mp4).unwrap_or_default();
    let Some(port) = spawn_throttled_server(bytes, 40) else {
        return;
    };
    let url = format!("http://127.0.0.1:{port}/slow.mp4");
    let out_str = out_dir.to_string_lossy().into_owned();

    let added = run_cli(
        &state,
        &[
            "media",
            "add",
            &url,
            "--output-dir",
            &out_str,
            "--quality",
            "best",
            "--json",
        ],
    );
    assert!(added.as_ref().is_some_and(|o| o.status.success()));

    let Ok(mut child) = Command::new(cli_bin())
        .arg("--state")
        .arg(&state)
        .arg("start")
        .spawn()
    else {
        return;
    };
    thread::sleep(std::time::Duration::from_millis(600));
    let paused = run_cli(&state, &["pause", "1"]);
    assert!(paused.as_ref().is_some_and(|o| o.status.success()));
    let _ = child.wait();

    let published = out_dir.join("slow.mp4");
    assert!(!published.exists());

    let resumed = run_cli(&state, &["resume", "1"]);
    assert!(resumed.as_ref().is_some_and(|o| o.status.success()));
    let restarted = run_cli(&state, &["start"]);
    assert!(restarted.as_ref().is_some_and(|o| o.status.success()));
    assert!(published.is_file());
    let history = run_cli(&state, &["history"]);
    assert!(
        history
            .as_ref()
            .is_some_and(|o| String::from_utf8_lossy(&o.stdout).contains("Completed"))
    );

    let state2 = tmp.path().join("state2");
    assert!(
        run_cli(
            &state2,
            &[
                "media",
                "add",
                &url,
                "--output-dir",
                &out_str,
                "--quality",
                "best"
            ],
        )
        .is_some_and(|o| o.status.success())
    );
    let staging = state2.join("media-staging").join("media-job-1");
    assert!(fs::create_dir_all(&staging).is_ok());
    let cancelled = run_cli(&state2, &["cancel", "1"]);
    assert!(cancelled.as_ref().is_some_and(|o| o.status.success()));
    assert!(!staging.exists());
}

#[test]
fn cli_missing_tools_do_not_break_native_downloads() {
    let Some(tmp) = TempDir::new().ok() else {
        return;
    };
    let state = tmp.path().join("state");
    let payload = b"native-direct-download-payload-0123456789".to_vec();
    let Some(port) = spawn_file_server(payload.clone()) else {
        return;
    };
    let url = format!("http://127.0.0.1:{port}/native.bin");
    let native_out = tmp.path().join("native.bin");

    let run_without_tools = |args: &[&str]| {
        Command::new(cli_bin())
            .env("JD_YTDLP", "/nonexistent/yt-dlp")
            .env("JD_FFMPEG", "/nonexistent/ffmpeg")
            .env("JD_FFPROBE", "/nonexistent/ffprobe")
            .arg("--state")
            .arg(&state)
            .args(args)
            .output()
            .ok()
    };

    let doctor = run_without_tools(&["tools", "doctor", "--json"]);
    assert!(doctor.as_ref().is_some_and(|o| o.status.success()));
    let doc_json: serde_json::Value =
        serde_json::from_slice(&doctor.map_or_else(Vec::new, |o| o.stdout))
            .unwrap_or(serde_json::Value::Null);
    assert_eq!(doc_json["ytdlp"]["available"], serde_json::json!(false));
    assert_eq!(doc_json["ffmpeg"]["available"], serde_json::json!(false));
    assert_eq!(doc_json["ffprobe"]["available"], serde_json::json!(false));

    let media_fail = run_without_tools(&[
        "media",
        "add",
        &url,
        "--output-dir",
        &tmp.path().to_string_lossy(),
    ]);
    assert!(media_fail.as_ref().is_some_and(|o| !o.status.success()));

    let empty_list = run_without_tools(&["media", "list", "--json"]);
    assert!(empty_list.as_ref().is_some_and(|o| o.status.success()));
    assert_eq!(
        String::from_utf8_lossy(&empty_list.map_or_else(Vec::new, |o| o.stdout)).trim(),
        "[]"
    );

    assert!(
        run_without_tools(&["add", &url, "--output", &native_out.to_string_lossy()])
            .is_some_and(|o| o.status.success())
    );
    assert!(run_without_tools(&["start"]).is_some_and(|o| o.status.success()));
    assert_eq!(fs::read(&native_out).unwrap_or_default(), payload);
}

fn verify_collision_policies(
    root: &Path,
    url: &str,
    out_dir: &Path,
    first_file: &Path,
    first_bytes: &[u8],
) {
    let out_str = out_dir.to_string_lossy().into_owned();
    let state2 = root.join("state2");
    let fail_args = [
        "media",
        "add",
        url,
        "--output-dir",
        &out_str,
        "--quality",
        "best",
        "--collision",
        "fail",
    ];
    assert!(run_cli(&state2, &fail_args).is_some_and(|o| o.status.success()));
    assert!(run_cli(&state2, &["start"]).is_some_and(|o| !o.status.success()));
    assert_eq!(fs::read(first_file).unwrap_or_default(), first_bytes);

    let state3 = root.join("state3");
    let rename_args = [
        "media",
        "add",
        url,
        "--output-dir",
        &out_str,
        "--quality",
        "best",
        "--collision",
        "rename",
    ];
    assert!(run_cli(&state3, &rename_args).is_some_and(|o| o.status.success()));
    assert!(run_cli(&state3, &["start"]).is_some_and(|o| o.status.success()));
    assert_eq!(fs::read(first_file).unwrap_or_default(), first_bytes);
    let count = fs::read_dir(out_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_file())
        .count();
    assert_eq!(count, 2);
}
