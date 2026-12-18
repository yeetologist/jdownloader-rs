use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

const PAYLOAD_SHA256: &str = "a0c39ec6afd37f4ea65233e5043b69ffc55534693159c7bc56f4593d47142219";

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_jd-cli"))
}

fn spawn_loopback(
    data: Arc<Vec<u8>>,
    served_partial: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) -> io::Result<(SocketAddr, thread::JoinHandle<()>)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let addr = listener.local_addr()?;
    let slow_first = Arc::new(AtomicBool::new(true));
    let handle = thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            let Ok((mut stream, _)) = listener.accept() else {
                thread::sleep(Duration::from_millis(10));
                continue;
            };
            let _ = stream.set_nonblocking(false);
            let Ok(cloned) = stream.try_clone() else {
                continue;
            };
            let mut reader = BufReader::new(cloned);
            let mut req_line = String::new();
            if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
                continue;
            }
            let mut range: Option<(usize, usize)> = None;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some(rest) = line
                    .to_ascii_lowercase()
                    .strip_prefix("range: bytes=")
                    .map(str::trim)
                    && let Some((s, e)) = rest.split_once('-')
                {
                    let start = s.parse::<usize>().unwrap_or(0);
                    let last = data.len().saturating_sub(1);
                    let end = e.parse::<usize>().unwrap_or(last).min(last);
                    range = Some((start, end));
                }
            }
            let total = data.len();
            if let Some((start, end)) = range {
                let slice = &data[start..=end];
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nAccept-Ranges: bytes\r\nETag: \"v1\"\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n",
                    slice.len(),
                    start,
                    end,
                    total
                );
                if stream.write_all(head.as_bytes()).is_err() {
                    continue;
                }
                if start > 0 && slow_first.swap(false, Ordering::SeqCst) {
                    let half = slice.len() / 2;
                    let _ = stream.write_all(&slice[..half]);
                    let _ = stream.flush();
                    served_partial.store(true, Ordering::SeqCst);
                    thread::sleep(Duration::from_secs(3));
                    let _ = stream.write_all(&slice[half..]);
                } else {
                    let _ = stream.write_all(slice);
                }
            } else {
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nAccept-Ranges: bytes\r\nETag: \"v1\"\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&data);
            }
        }
    });
    Ok((addr, handle))
}

#[test]
fn offline_collect_preserves_pixeldrain_alt_album_and_deduplicates() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let input = "https://pixeldrain.eu.cc/#album=PfYpEZVA&item=0\n\
                 https://pixeldrain.com/l/PfYpEZVA#item=0\n\
                 https://pixeldrain.eu.cc/api/file/Abc12345\n\
                 https://pixeldrain.com/u/Abc12345\n\
                 https://filester.me/d/TzSWRty\n\
                 https://pixeldrain.eu.cc/#album=PfYpEZVA&item=0\n";
    let mut child = cli()
        .args(["--state", state.to_str().unwrap(), "grab", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );

    let list = cli()
        .args(["--state", state.to_str().unwrap(), "links"])
        .output()
        .unwrap();
    assert!(list.status.success());
    let stdout = String::from_utf8_lossy(&list.stdout);
    assert!(stdout.contains("https://pixeldrain.eu.cc/#album=PfYpEZVA&item=0"));
    assert!(stdout.contains("https://pixeldrain.com/l/PfYpEZVA#item=0"));
    assert!(stdout.contains("https://pixeldrain.com/u/Abc12345"));
    assert!(stdout.contains("https://filester.me/d/TzSWRty"));
    assert_eq!(stdout.lines().count(), 4);
}

#[test]
fn synthetic_loopback_collect_promote_interrupt_resume_verify_history() {
    let data = Arc::new(vec![0x5Au8; 1_500_000]);
    let served_partial = Arc::new(AtomicBool::new(false));
    let stop = Arc::new(AtomicBool::new(false));
    let (addr, handle) = spawn_loopback(
        Arc::clone(&data),
        Arc::clone(&served_partial),
        Arc::clone(&stop),
    )
    .unwrap();

    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let out_file = dir.path().join("sample.bin");
    let url = format!("http://{addr}/sample.bin");

    let mut grab = cli()
        .args(["--state", state.to_str().unwrap(), "grab", "-"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    grab.stdin
        .take()
        .unwrap()
        .write_all(url.as_bytes())
        .unwrap();
    assert!(grab.wait().unwrap().success());

    let check = cli()
        .args(["--state", state.to_str().unwrap(), "check", "1"])
        .output()
        .unwrap();
    assert!(check.status.success());
    assert!(String::from_utf8_lossy(&check.stdout).contains("available=true"));

    let promote = cli()
        .args([
            "--state",
            state.to_str().unwrap(),
            "add-link",
            "1",
            "--output",
            out_file.to_str().unwrap(),
            "--sha256",
            PAYLOAD_SHA256,
        ])
        .output()
        .unwrap();
    assert!(promote.status.success());

    let mut first_run = cli()
        .args([
            "--state",
            state.to_str().unwrap(),
            "start",
            "--connections",
            "1",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    for _ in 0..200 {
        if served_partial.load(Ordering::SeqCst) {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let _ = first_run.kill();
    let _ = first_run.wait();

    let resume_run = cli()
        .args([
            "--state",
            state.to_str().unwrap(),
            "start",
            "--connections",
            "1",
        ])
        .output()
        .unwrap();
    assert!(
        resume_run.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&resume_run.stderr)
    );
    assert_eq!(fs::read(&out_file).unwrap(), *data);

    let history = cli()
        .args(["--state", state.to_str().unwrap(), "history"])
        .output()
        .unwrap();
    assert!(history.status.success());
    assert!(String::from_utf8_lossy(&history.stdout).contains("Completed"));

    stop.store(true, Ordering::Relaxed);
    let _ = handle.join();
}
