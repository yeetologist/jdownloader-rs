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
