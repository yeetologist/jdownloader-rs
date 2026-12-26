mod support {
    pub mod loopback;
}

use serde_json::Value;
use std::{
    fs,
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use support::loopback::{SCALE, bad, media, serve};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct Cli {
    state: PathBuf,
    cwd: PathBuf,
    port: u16,
}

impl Cli {
    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_jd-cli"));
        c.current_dir(&self.cwd)
            .env("JD_XFS_LOOPBACK_PORT", self.port.to_string())
            .env("JD_VIDEO_LOOPBACK_PORT", self.port.to_string())
            .env("JD_DESKTOP_ERRORS", "1")
            .arg("--state")
            .arg(&self.state)
            .args(args);
        c
    }

    fn run(&self, args: &[&str], input: &str) -> io::Result<Output> {
        let mut child = self
            .command(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        child
            .stdin
            .take()
            .ok_or_else(bad)?
            .write_all(input.as_bytes())?;
        child.wait_with_output()
    }

    fn ok(&self, args: &[&str], input: &str) -> io::Result<String> {
        let out = self.run(args, input)?;
        assert!(
            out.status.success(),
            "{args:?} code={:?} stderr={}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        );
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn code(&self, args: &[&str], input: &str) -> io::Result<Option<i32>> {
        Ok(self.run(args, input)?.status.code())
    }

    fn rows(&self) -> TestResult<Vec<Value>> {
        let listing: Value = serde_json::from_str(&self.ok(&["links", "--json"], "")?)?;
        Ok(listing["links"].as_array().ok_or_else(bad)?.clone())
    }
}

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/video")
}

fn setup(port: u16) -> TestResult<(tempfile::TempDir, Cli)> {
    let dir = tempfile::tempdir()?;
    let cli = Cli {
        state: dir.path().join("state"),
        cwd: dir.path().join("out"),
        port,
    };
    fs::create_dir_all(&cli.cwd)?;
    Ok((dir, cli))
}

#[test]
fn video_aliases_dedupe_check_and_transfer_with_resume() -> TestResult {
    let srv = serve("video")?;
    let (_dir, cli) = setup(srv.port)?;

    let pasted = [
        "https://www.kvs-demo.com/video/422/crypted-demo/",
        "https://kvs-demo.com/videos/422/other-slug/",
        "https://kvs-demo.com/embed/422/",
        "https://streamcash.to/watch/AbCd123456",
        "https://www.streamcash.to/embed/AbCd123456",
        "https://my3cloud.com/e/abc123def456",
        "https://www.my3cloud.com/d/abc123def456",
        "https://kvs-demo.com/videos/503/private-clip/",
        "https://streamcash.to/watch/Proc123456",
        "https://streamcash.to/watch/NoSrc12345",
        "https://my3cloud.com/e/guard1234567",
        "https://other.example.test/video/422/crypted-demo/",
    ]
    .join("\n");

    cli.ok(&["grab", "-", "--expand", "--json"], &pasted)?;
    let rows = cli.rows()?;
    assert_eq!(rows.len(), 8);

    let providers: Vec<&str> = rows
        .iter()
        .filter_map(|r| r["route"]["provider"].as_str())
        .collect();
    assert!(providers.contains(&"kvs-demo"));
    assert!(providers.contains(&"streamcash"));
    assert!(providers.contains(&"my3cloud"));
    assert!(providers.contains(&"direct"));

    let kvs_check = cli.ok(&["check", "1"], "")?;
    assert!(kvs_check.contains("crypted demo.mp4"));
    assert!(
        kvs_check.contains(&(4096 * SCALE).to_string()),
        "{kvs_check}"
    );

    let sc_check = cli.ok(&["check", "2"], "")?;
    assert!(sc_check.contains("Sample & Clip.mp4"));

    let my3_check = cli.ok(&["check", "3"], "")?;
    assert!(my3_check.contains("Dood Sample.mp4"));

    assert_eq!(cli.code(&["check", "4"], "")?, Some(81));
    assert_eq!(cli.code(&["check", "5"], "")?, Some(78));
    assert_eq!(cli.code(&["check", "6"], "")?, Some(73));
    assert_eq!(cli.code(&["check", "7"], "")?, Some(82));

    cli.ok(&["add-link", "1"], "")?;
    cli.ok(&["add-link", "3"], "")?;
    assert_eq!(cli.code(&["add-link", "4"], "")?, Some(81));
    assert_eq!(cli.code(&["add-link", "7"], "")?, Some(82));

    let mut first = cli
        .command(&["start", "--connections", "1"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    for _ in 0..1000 {
        if srv.seen.interrupted.load(Ordering::SeqCst) {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert!(srv.seen.interrupted.load(Ordering::SeqCst));
    thread::sleep(Duration::from_millis(250));
    first.kill()?;
    first.wait()?;

    cli.ok(&["start", "--connections", "4"], "")?;

    let resumed = srv.seen.resumed_from.lock().map_err(|_| bad())?.clone();
    assert!(
        resumed.iter().any(|s| *s > 0),
        "expected ranged resume after kill"
    );
    assert_eq!(
        fs::read(cli.cwd.join("crypted demo.mp4"))?,
        media(4096 * SCALE)
    );
    assert_eq!(
        fs::read(cli.cwd.join("Dood Sample.mp4"))?,
        media(2048 * SCALE)
    );

    let kvs_hist = cli.ok(&["history", "--provider", "kvs-demo"], "")?;
    assert!(kvs_hist.contains("crypted demo.mp4"));
    let my3_hist = cli.ok(&["history", "--provider", "my3cloud"], "")?;
    assert!(my3_hist.contains("Dood Sample.mp4"));
    Ok(())
}

fn synthetic_ts_bytes() -> TestResult<Vec<u8>> {
    let out = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=64x64:d=1.0",
            "-c:v",
            "mpeg2video",
            "-f",
            "mpegts",
            "pipe:1",
        ])
        .output()?;
    assert!(
        out.status.success(),
        "ffmpeg synthetic ts generation failed"
    );
    assert_ne!(out.stdout.len(), 0);
    Ok(out.stdout)
}

fn serve_hls(ts: Vec<u8>, lower: Arc<AtomicBool>) -> io::Result<(u16, Arc<AtomicBool>)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let watch_html = fs::read_to_string(fixture_dir().join("sc_watch.html"))?;
    let master = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1000000,RESOLUTION=64x64\nhigh.m3u8\n";
    let media_pl = "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:1\n#EXTINF:1.0,\nseg0.ts\n#EXT-X-ENDLIST\n";
    thread::spawn(move || {
        while !flag.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut s, _)) => {
                    let _ = s.set_nonblocking(false);
                    let mut buf = [0u8; 4096];
                    let n = s.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/");
                    let (status, ctype, body): (&str, &str, &[u8]) = match path {
                        "/watch/AbCd123456" => ("200 OK", "text/html", watch_html.as_bytes()),
                        "/hls/AbCd123456/index.m3u8" => {
                            let advertised = if lower.load(Ordering::SeqCst) {
                                "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=3000,RESOLUTION=32x32\nhigh.m3u8\n"
                            } else {
                                master
                            };
                            (
                                "200 OK",
                                "application/vnd.apple.mpegurl",
                                advertised.as_bytes(),
                            )
                        }
                        "/hls/AbCd123456/high.m3u8" => (
                            "200 OK",
                            "application/vnd.apple.mpegurl",
                            media_pl.as_bytes(),
                        ),
                        "/hls/AbCd123456/seg0.ts" => ("200 OK", "video/mp2t", ts.as_slice()),
                        _ => ("404 Not Found", "text/html", b"not found"),
                    };
                    let head = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = s.write_all(head.as_bytes());
                    let _ = s.write_all(body);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });
    Ok((port, stop))
}

#[test]
fn streamcash_hls_downloads_and_publishes_via_ffmpeg() -> TestResult {
    let ts = synthetic_ts_bytes()?;
    let (port, stop) = serve_hls(ts, Arc::new(AtomicBool::new(false)))?;
    let (_dir, cli) = setup(port)?;

    cli.ok(&["grab", "https://streamcash.to/embed/AbCd123456"], "")?;
    cli.ok(&["add-link", "1"], "")?;

    let missing_ffmpeg = cli
        .command(&["start"])
        .env("JD_FFMPEG", "/nonexistent/ffmpeg")
        .output()?;
    assert!(!missing_ffmpeg.status.success());
    assert!(
        String::from_utf8_lossy(&missing_ffmpeg.stderr).contains("ffmpeg"),
        "{}",
        String::from_utf8_lossy(&missing_ffmpeg.stderr)
    );
    assert!(!cli.cwd.join("Sample & Clip.mp4").exists());

    cli.ok(&["resume", "1"], "")?;
    cli.ok(&["start"], "")?;

    let out_file = cli.cwd.join("Sample & Clip.mp4");
    assert!(out_file.exists());
    assert!(fs::metadata(&out_file)?.len() > 0);

    let hist = cli.ok(&["history", "--provider", "streamcash"], "")?;
    assert!(hist.contains("Sample & Clip.mp4"));

    stop.store(true, Ordering::Relaxed);
    let _ = TcpStream::connect(("127.0.0.1", port));
    Ok(())
}

#[test]
fn streamcash_online_add_pins_variant_across_restart() -> TestResult {
    let lower = Arc::new(AtomicBool::new(false));
    let (port, stop) = serve_hls(synthetic_ts_bytes()?, Arc::clone(&lower))?;
    let (_dir, cli) = setup(port)?;
    cli.ok(
        &["grab", "-", "--expand", "--json"],
        "https://streamcash.to/embed/AbCd123456",
    )?;
    assert_eq!(cli.rows()?[0]["meta"]["variant"], "64x64");
    cli.ok(&["add-link", "1"], "")?;
    lower.store(true, Ordering::SeqCst);
    let refused = cli.run(&["start"], "")?;
    assert!(!refused.status.success());
    assert!(!cli.cwd.join("Sample & Clip.mp4").exists());
    lower.store(false, Ordering::SeqCst);
    cli.ok(&["resume", "1"], "")?;
    cli.ok(&["start"], "")?;
    assert!(cli.cwd.join("Sample & Clip.mp4").is_file());
    stop.store(true, Ordering::Relaxed);
    Ok(())
}
