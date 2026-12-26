use serde_json::Value;
use std::{
    fmt::Write as _,
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::{Command, Output, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
};

const K2S_PAYLOAD: &[u8] = b"0123456789abcdef_k2s_synthetic_payload_bytes_end";
const K2S_MD5: &str = "4694560a8ad2990ca5141ef497b9ac60";
const TB_PAYLOAD: &[u8] = b"turbobit_synthetic_payload_for_md5_and_resume_check";
const TB_MD5: &str = "01aa7a42e4e20ffd0a23d589bd2126d8";

struct Cli {
    dir: tempfile::TempDir,
    env: Vec<(&'static str, String)>,
}

impl Cli {
    fn new(env: Vec<(&'static str, String)>) -> io::Result<Self> {
        Ok(Self {
            dir: tempfile::tempdir()?,
            env,
        })
    }

    fn state(&self) -> &Path {
        self.dir.path()
    }

    fn run(&self, args: &[&str], stdin_data: &str) -> io::Result<Output> {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_jd-cli"));
        cmd.arg("--state").arg(self.state()).args(args);
        cmd.env("JD_DESKTOP_ERRORS", "1");
        for (k, v) in &self.env {
            cmd.env(k, v);
        }
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn()?;
        if !stdin_data.is_empty()
            && let Some(mut stdin) = child.stdin.take()
        {
            stdin.write_all(stdin_data.as_bytes())?;
        }
        child.wait_with_output()
    }

    fn ok(&self, args: &[&str], stdin_data: &str) -> io::Result<String> {
        let out = self.run(args, stdin_data)?;
        assert!(
            out.status.success(),
            "args={args:?} code={:?} stdout={} stderr={}",
            out.status.code(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).map_err(io::Error::other)
    }
}

type HttpReq = (String, Vec<(String, String)>, Vec<u8>);

fn read_http(stream: &mut TcpStream) -> io::Result<HttpReq> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut first = String::new();
    let _ = reader.read_line(&mut first)?;
    let path = first
        .split_whitespace()
        .nth(1)
        .unwrap_or_default()
        .to_owned();
    let mut headers = Vec::new();
    let mut len = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let k_low = k.trim().to_ascii_lowercase();
            let v_trim = v.trim().to_owned();
            if k_low == "content-length" {
                len = v_trim.parse().unwrap_or(0);
            }
            headers.push((k_low, v_trim));
        }
    }
    let mut body = vec![0u8; len];
    if len > 0 {
        reader.read_exact(&mut body)?;
    }
    Ok((path, headers, body))
}

fn send_http(stream: &mut TcpStream, status: &str, ct: &str, extra: &[(&str, &str)], body: &[u8]) {
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in extra {
        let _ = write!(head, "{k}: {v}\r\n");
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
}

fn handle_k2s(
    stream: &mut TcpStream,
    path: &str,
    headers: &[(String, String)],
    text: &str,
    dl_hits: &AtomicUsize,
    geturl_hits: &AtomicUsize,
) {
    let len = K2S_PAYLOAD.len();
    if path == "/api/v2/getfilestatus" {
        if text.contains("root111111111") {
            let resp = format!(
                r#"{{"status":"success","code":200,"name":"K2sRoot","is_available":true,"is_folder":true,"files":[
                    {{"id":"aaa1111111111","name":"pub.bin","is_available":true,"is_folder":false,"size":{len},"md5":"{K2S_MD5}","access":"public"}},
                    {{"id":"sub1111111111","name":"SubDir","is_available":true,"is_folder":true}},
                    {{"id":"bad1111111111","name":"Locked","is_available":true,"is_folder":true}}
                ]}}"#
            );
            send_http(stream, "200 OK", "application/json", &[], resp.as_bytes());
        } else if text.contains("sub1111111111") {
            let resp = r#"{"status":"success","code":200,"name":"SubDir","is_available":true,"is_folder":true,"files":[
                {"id":"bbb2222222222","name":"prem.bin","is_available":true,"is_folder":false,"size":999,"access":"premium"},
                {"id":"ccc3333333333","name":"gone.bin","is_available":false,"is_folder":false,"size":10}
            ]}"#;
            send_http(stream, "200 OK", "application/json", &[], resp.as_bytes());
        } else {
            send_http(
                stream,
                "403 Forbidden",
                "application/json",
                &[],
                br#"{"status":"error","code":403,"errorCode":10,"message":"Unauthorized"}"#,
            );
        }
    } else if path == "/api/v2/getfilesinfo" {
        let resp = if text.contains("aaa1111111111") {
            format!(
                r#"{{"status":"success","code":200,"files":[{{"id":"aaa1111111111","name":"pub.bin","is_available":true,"is_folder":false,"size":{len},"md5":"{K2S_MD5}","access":"public"}}]}}"#
            )
        } else if text.contains("cap1111111111") {
            r#"{"status":"success","code":200,"files":[{"id":"cap1111111111","name":"cap.bin","is_available":true,"is_folder":false,"size":12,"access":"public"}]}"#.to_owned()
        } else if text.contains("lim1111111111") {
            r#"{"status":"success","code":200,"files":[{"id":"lim1111111111","name":"lim.bin","is_available":true,"is_folder":false,"size":12,"access":"public"}]}"#.to_owned()
        } else {
            r#"{"status":"success","code":200,"files":[]}"#.to_owned()
        };
        send_http(stream, "200 OK", "application/json", &[], resp.as_bytes());
    } else if path == "/api/v2/geturl" {
        if text.contains("cap1111111111") {
            send_http(
                stream,
                "406 Not Acceptable",
                "application/json",
                &[],
                br#"{"status":"error","code":406,"errorCode":30,"message":"Captcha required"}"#,
            );
        } else if text.contains("lim1111111111") {
            send_http(
                stream,
                "406 Not Acceptable",
                "application/json",
                &[],
                br#"{"status":"error","code":406,"errorCode":42,"errors":[{"code":5,"timeRemaining":"240.000000"}]}"#,
            );
        } else {
            let n = geturl_hits.fetch_add(1, Ordering::SeqCst);
            let resp = format!(
                r#"{{"status":"success","code":200,"url":"https://dl1.k2s.cc/tmp/tok{n}"}}"#
            );
            send_http(stream, "200 OK", "application/json", &[], resp.as_bytes());
        }
    } else if path.starts_with("/tmp/tok") {
        serve_k2s_bytes(stream, headers, dl_hits);
    } else {
        send_http(stream, "404 Not Found", "text/plain", &[], b"nope");
    }
}

fn serve_k2s_bytes(stream: &mut TcpStream, headers: &[(String, String)], dl_hits: &AtomicUsize) {
    let len = K2S_PAYLOAD.len();
    let hit = dl_hits.fetch_add(1, Ordering::SeqCst);
    let range = headers
        .iter()
        .find(|(k, _)| k == "range")
        .map(|(_, v)| v.as_str());
    if hit == 0 {
        send_http(stream, "401 Unauthorized", "text/plain", &[], b"expired");
    } else if hit == 1 && range.is_none() {
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {len}\r\nAccept-Ranges: bytes\r\nETag: \"k2s-v1\"\r\nConnection: close\r\n\r\n"
        );
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(&K2S_PAYLOAD[..16]);
    } else if let Some(r) = range
        && let Some((s_str, e_str)) = r.strip_prefix("bytes=").and_then(|s| s.split_once('-'))
        && let Ok(start) = s_str.parse::<usize>()
    {
        let end = if e_str.is_empty() {
            len - 1
        } else {
            e_str.parse::<usize>().unwrap_or(len - 1).min(len - 1)
        };
        let cr = format!("bytes {start}-{end}/{len}");
        send_http(
            stream,
            "206 Partial Content",
            "application/octet-stream",
            &[
                ("Accept-Ranges", "bytes"),
                ("Content-Range", &cr),
                ("ETag", "\"k2s-v1\""),
            ],
            &K2S_PAYLOAD[start..=end],
        );
    } else {
        send_http(
            stream,
            "200 OK",
            "application/octet-stream",
            &[("Accept-Ranges", "bytes"), ("ETag", "\"k2s-v1\"")],
            K2S_PAYLOAD,
        );
    }
}

fn handle_turbobit(
    stream: &mut TcpStream,
    path: &str,
    headers: &[(String, String)],
    text: &str,
    saw_ref: &AtomicBool,
    dl_hits: &AtomicUsize,
) {
    let len = TB_PAYLOAD.len();
    if path.starts_with("/downloadfolder/gridFile") {
        if path.contains("rootId=100") {
            let resp = r#"{"total":1,"records":3,"userdata":{"path":[{"name":"TbRoot"}]},"rows":[
                {"id":"AbCdEf123456","cell":["1","f","<a target='_blank' href='/AbCdEf123456.html'>tb.bin</a>","4 KB"]},
                {"id":"200","cell":["2","d","SubOk",""]},
                {"id":"300","cell":["3","d","SubGone",""]}
            ]}"#;
            send_http(stream, "200 OK", "application/json", &[], resp.as_bytes());
        } else if path.contains("rootId=200") {
            let resp = r#"{"total":1,"records":1,"userdata":{"path":[{"name":"SubOk"}]},"rows":[
                {"id":"abcdef123456","cell":["1","f","<a target='_blank' href='/abcdef123456.html'>lower.bin</a>","2 KB"]}
            ]}"#;
            send_http(stream, "200 OK", "application/json", &[], resp.as_bytes());
        } else {
            send_http(stream, "404 Not Found", "application/json", &[], b"{}");
        }
    } else if path == "/api/download/info" {
        if text.contains("AbCdEf123456") {
            let resp = format!(
                r#"{{"file":{{"id":"AbCdEf123456","name":"tb.bin","size":{len}}},"premiumOnlyDownload":false,"freeDownloadSize":1048576}}"#
            );
            send_http(stream, "200 OK", "application/json", &[], resp.as_bytes());
        } else if text.contains("PremOnly0001") {
            let resp = r#"{"file":{"id":"PremOnly0001","name":"prem.bin","size":100},"premiumOnlyDownload":true,"freeDownloadSize":1048576}"#;
            send_http(stream, "200 OK", "application/json", &[], resp.as_bytes());
        } else if text.contains("CapFile00001") {
            let resp = r#"{"file":{"id":"CapFile00001","name":"cap.bin","size":100},"premiumOnlyDownload":false,"freeDownloadSize":1048576}"#;
            send_http(stream, "200 OK", "application/json", &[], resp.as_bytes());
        } else {
            send_http(
                stream,
                "400 Bad Request",
                "application/json",
                &[],
                br#"{"error_name":"file_is_not_available_for_download","data":[]}"#,
            );
        }
    } else if path == "/api/download/free/init" {
        if text.contains("AbCdEf123456") {
            let resp =
                format!(r#"{{"downloadUrl":"https://dl1.turbobit.net/dl/tb.bin?md5={TB_MD5}"}}"#);
            send_http(stream, "200 OK", "application/json", &[], resp.as_bytes());
        } else {
            send_http(stream, "200 OK", "application/json", &[], b"{}");
        }
    } else if path == "/api/captcha" {
        send_http(
            stream,
            "200 OK",
            "application/json",
            &[],
            br#"{"driver":"turnstile","index":1,"publicKey":"pk"}"#,
        );
    } else if path.starts_with("/dl/tb.bin") {
        if headers.iter().any(|(k, _)| k == "referer") {
            saw_ref.store(true, Ordering::SeqCst);
        }
        if dl_hits.fetch_add(1, Ordering::SeqCst) == 0 {
            send_http(stream, "403 Forbidden", "text/html", &[], b"expired");
        } else {
            send_http(
                stream,
                "200 OK",
                "application/octet-stream",
                &[("Accept-Ranges", "bytes"), ("ETag", "\"tb-v1\"")],
                TB_PAYLOAD,
            );
        }
    } else {
        send_http(stream, "404 Not Found", "text/plain", &[], b"nope");
    }
}

fn spawn_server(
    handler: impl Fn(&mut TcpStream, &str, &[(String, String)], &str) + Send + 'static,
) -> io::Result<(u16, Arc<AtomicBool>, thread::JoinHandle<()>)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_srv = Arc::clone(&stop);
    let handle = thread::spawn(move || {
        let _ = listener.set_nonblocking(true);
        while !stop_srv.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    if let Ok((path, headers, body)) = read_http(&mut stream) {
                        let text = String::from_utf8_lossy(&body);
                        handler(&mut stream, &path, &headers, &text);
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });
    Ok((port, stop, handle))
}

fn assert_k2s_rows(cli: &Cli) -> io::Result<()> {
    let links_json: Value =
        serde_json::from_str(&cli.ok(&["links", "--json"], "")?).map_err(io::Error::other)?;
    let rows = links_json["links"]
        .as_array()
        .ok_or(io::ErrorKind::InvalidData)?;
    assert_eq!(rows.len(), 4);
    assert!(
        rows.iter()
            .any(|r| r["route"]["kind"] == "container" && r["meta"]["restriction"] == "private")
    );
    assert_eq!(
        rows.iter().filter(|r| r["route"]["kind"] == "file").count(),
        3
    );
    assert!(rows.iter().any(|r| {
        r["route"]["provider"] == "keep2share"
            && r["meta"]["name"] == "pub.bin"
            && r["meta"]["size"] == K2S_PAYLOAD.len() as u64
            && r["meta"]["checksum"]["hex"] == K2S_MD5
    }));
    assert!(
        rows.iter()
            .any(|r| { r["meta"]["name"] == "prem.bin" && r["meta"]["restriction"] == "premium" })
    );
    assert!(
        rows.iter()
            .any(|r| { r["meta"]["name"] == "gone.bin" && r["meta"]["restriction"] == "removed" })
    );
    Ok(())
}

#[test]
fn k2s_folder_crawl_restrictions_renewal_resume_and_waits() -> io::Result<()> {
    let dl_hits = Arc::new(AtomicUsize::new(0));
    let geturl_hits = Arc::new(AtomicUsize::new(0));
    let dl_srv = Arc::clone(&dl_hits);
    let gu_srv = Arc::clone(&geturl_hits);
    let (port, stop, srv) = spawn_server(move |s, path, headers, text| {
        handle_k2s(s, path, headers, text, &dl_srv, &gu_srv);
    })?;

    let cli = Cli::new(vec![("JD_K2S_LOOPBACK_PORT", port.to_string())])?;
    let expand = cli.run(
        &["grab", "-", "--expand", "--json"],
        "https://keep2share.cc/folder/ROOT111111111\n",
    )?;
    assert_eq!(expand.status.code(), Some(71));

    assert_k2s_rows(&cli)?;

    let _ = cli.ok(
        &["grab", "-"],
        "https://keep2.cc/f/AAA1111111111/other.bin\n",
    )?;
    let links_after: Value =
        serde_json::from_str(&cli.ok(&["links", "--json"], "")?).map_err(io::Error::other)?;
    assert_eq!(
        links_after["links"]
            .as_array()
            .ok_or(io::ErrorKind::InvalidData)?
            .len(),
        4
    );

    let out_dir = tempfile::tempdir()?;
    let pub_out = out_dir.path().join("pub.bin");
    let pub_str = pub_out.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    cli.ok(
        &[
            "add",
            "https://k2s.cc/file/aaa1111111111",
            "--output",
            pub_str,
        ],
        "",
    )?;
    let first_start = cli.run(&["start", "--connections", "4"], "")?;
    if !first_start.status.success() || !pub_out.exists() {
        let _ = cli.run(&["resume", "1"], "")?;
        cli.ok(&["start", "--connections", "4"], "")?;
    }
    assert_eq!(std::fs::read(&pub_out)?, K2S_PAYLOAD);
    assert!(geturl_hits.load(Ordering::SeqCst) >= 2);
    assert!(dl_hits.load(Ordering::SeqCst) >= 2);
    assert!(
        cli.ok(&["history", "--provider", "keep2share"], "")?
            .contains("pub.bin")
    );

    let cap_out = out_dir.path().join("cap.bin");
    let cap_str = cap_out.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    assert_eq!(
        cli.run(
            &[
                "add",
                "https://k2s.cc/file/cap1111111111",
                "--output",
                cap_str
            ],
            ""
        )?
        .status
        .code(),
        Some(70)
    );
    assert!(!cap_out.exists());

    let lim_out = out_dir.path().join("lim.bin");
    let lim_str = lim_out.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    assert_eq!(
        cli.run(
            &[
                "add",
                "https://k2s.cc/file/lim1111111111",
                "--output",
                lim_str
            ],
            ""
        )?
        .status
        .code(),
        Some(65)
    );

    stop.store(true, Ordering::Relaxed);
    let _ = srv.join();
    Ok(())
}

#[test]
fn turbobit_folder_crawl_no_referer_md5_resume_captcha_and_disabled_siblings() -> io::Result<()> {
    let saw_ref = Arc::new(AtomicBool::new(false));
    let dl_hits = Arc::new(AtomicUsize::new(0));
    let ref_srv = Arc::clone(&saw_ref);
    let dl_srv = Arc::clone(&dl_hits);
    let (port, stop, srv) = spawn_server(move |s, path, headers, text| {
        handle_turbobit(s, path, headers, text, &ref_srv, &dl_srv);
    })?;

    let cli = Cli::new(vec![("JD_TURBOBIT_LOOPBACK_PORT", port.to_string())])?;
    check_turbobit_folder(&cli)?;
    let _ = cli.ok(
        &["grab", "-"],
        "https://fileboom.me/file/aaa1111111111\nhttps://tezfiles.com/file/aaa1111111111\nhttps://hitfile.net/AbCdEf123456\n",
    )?;
    let all_json: Value =
        serde_json::from_str(&cli.ok(&["links", "--json"], "")?).map_err(io::Error::other)?;
    let all_rows = all_json["links"]
        .as_array()
        .ok_or(io::ErrorKind::InvalidData)?;
    for host in ["fileboom.me", "tezfiles.com", "hitfile.net"] {
        let row = all_rows
            .iter()
            .find(|r| r["url"].as_str().is_some_and(|u| u.contains(host)))
            .ok_or(io::ErrorKind::NotFound)?;
        assert_eq!(
            row["route"]["provider"], "direct",
            "{host} must not be enabled"
        );
    }

    let out_dir = tempfile::tempdir()?;
    let tb_out = out_dir.path().join("tb.bin");
    let tb_str = tb_out.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    cli.ok(
        &[
            "add",
            "https://www.turbo.to/AbCdEf123456/other.html",
            "--output",
            tb_str,
        ],
        "",
    )?;
    cli.ok(&["start", "--connections", "4"], "")?;
    assert_eq!(std::fs::read(&tb_out)?, TB_PAYLOAD);
    assert!(!saw_ref.load(Ordering::SeqCst));
    assert!(dl_hits.load(Ordering::SeqCst) >= 2);
    assert!(
        cli.ok(&["history", "--provider", "turbobit"], "")?
            .contains("tb.bin")
    );

    let prem_out = out_dir.path().join("prem.bin");
    let prem_str = prem_out.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    assert_eq!(
        cli.run(
            &[
                "add",
                "https://turbobit.net/PremOnly0001.html",
                "--output",
                prem_str
            ],
            ""
        )?
        .status
        .code(),
        Some(69)
    );

    let cap_out = out_dir.path().join("cap.bin");
    let cap_str = cap_out.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    assert_eq!(
        cli.run(
            &[
                "add",
                "https://turbobit.net/CapFile00001.html",
                "--output",
                cap_str
            ],
            ""
        )?
        .status
        .code(),
        Some(70)
    );

    stop.store(true, Ordering::Relaxed);
    let _ = srv.join();
    Ok(())
}

fn check_turbobit_folder(cli: &Cli) -> io::Result<()> {
    let expand = cli.run(
        &["grab", "-", "--expand", "--json"],
        "https://turbobit.net/download/folder/100\n",
    )?;
    assert_eq!(expand.status.code(), Some(71));

    let links_json: Value =
        serde_json::from_str(&cli.ok(&["links", "--json"], "")?).map_err(io::Error::other)?;
    let rows = links_json["links"]
        .as_array()
        .ok_or(io::ErrorKind::InvalidData)?;
    assert_eq!(rows.len(), 3);
    assert!(
        rows.iter()
            .any(|r| r["route"]["kind"] == "container" && r["meta"]["availability"] == "error")
    );
    assert_eq!(
        rows.iter().filter(|r| r["route"]["kind"] == "file").count(),
        2
    );
    assert!(rows.iter().any(|r| {
        r["route"]["provider"] == "turbobit"
            && r["meta"]["name"] == "tb.bin"
            && r["meta"]["reason"] == "estimated size from folder listing"
    }));
    assert!(rows.iter().any(|r| r["meta"]["name"] == "lower.bin"));

    Ok(())
}
