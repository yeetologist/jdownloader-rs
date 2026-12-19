#[cfg(test)]
mod rapidgator_cli {
    use serde_json::Value;
    use std::{
        fmt::Write as _,
        fs,
        io::{Read, Write},
        net::{Ipv4Addr, TcpListener},
        path::Path,
        process::{Command, Output, Stdio},
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, AtomicUsize, Ordering},
        },
        thread,
        time::Duration,
    };

    const LOOPBACK: &str = "JD_RAPIDGATOR_LOOPBACK_PORT";
    const FID_ONLINE: &str = "0123456789abcdef0123456789abcdef";
    const FID_HOTLINK: &str = "11111111111111111111111111111111";
    const FID_REMOVED: &str = "22222222222222222222222222222222";
    const FID_PREMIUM: &str = "33333333333333333333333333333333";
    const FID_ACCOUNT: &str = "44444444444444444444444444444444";
    const FID_PASSWORD: &str = "55555555555555555555555555555555";
    const FID_RATE: &str = "66666666666666666666666666666666";
    const FID_CAPTCHA: &str = "77777777777777777777777777777777";
    const FID_BADMD5: &str = "88888888888888888888888888888888";
    const FID_RESUME: &str = "99999999999999999999999999999999";
    const FID_HTMLERR: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const FREE_MD5: &str = "744e11eab6ec0d3cbfa66dd229c0e149";
    const TIMER_MD5: &str = "0618c2eec59bb80a9f0c9ddf396622c6";

    struct FakeServer {
        port: u16,
        stop: Arc<AtomicBool>,
        requests: Arc<Mutex<Vec<String>>>,
        rate_recovered: Arc<AtomicBool>,
        payload_hotlink: Vec<u8>,
        payload_resume: Vec<u8>,
    }

    impl FakeServer {
        fn start() -> Self {
            let payload_hotlink = b"rapidgator-hotlink-exact-bytes-1234567890".to_vec();
            let payload_resume = vec![b'R'; 2 * 1024 * 1024];

            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            listener.set_nonblocking(true).unwrap();
            let port = listener.local_addr().unwrap().port();
            let stop = Arc::new(AtomicBool::new(false));
            let requests = Arc::new(Mutex::new(Vec::new()));
            let rate_recovered = Arc::new(AtomicBool::new(false));
            let resume_drops = Arc::new(AtomicUsize::new(0));

            let s = Arc::clone(&stop);
            let reqs = Arc::clone(&requests);
            let rec = Arc::clone(&rate_recovered);
            let ph = payload_hotlink.clone();
            let pr = payload_resume.clone();

            thread::spawn(move || {
                while !s.load(Ordering::SeqCst) {
                    let Ok((mut stream, _)) = listener.accept() else {
                        thread::sleep(Duration::from_millis(5));
                        continue;
                    };
                    stream.set_nonblocking(false).ok();
                    stream.set_read_timeout(Some(Duration::from_secs(2))).ok();
                    let mut buf = [0u8; 8192];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        continue;
                    }
                    let raw = String::from_utf8_lossy(&buf[..n]).into_owned();
                    reqs.lock().unwrap().push(raw.clone());
                    let target = raw
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/");
                    let range = raw
                        .lines()
                        .find(|l| l.to_ascii_lowercase().starts_with("range:"))
                        .map(str::to_owned);
                    handle_file_request(
                        &mut stream,
                        target,
                        range.as_deref(),
                        &rec,
                        &resume_drops,
                        &ph,
                        &pr,
                    );
                }
            });

            Self {
                port,
                stop,
                requests,
                rate_recovered,
                payload_hotlink,
                payload_resume,
            }
        }
    }

    impl Drop for FakeServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
        }
    }

    fn handle_file_request(
        stream: &mut std::net::TcpStream,
        target: &str,
        range: Option<&str>,
        rate_recovered: &AtomicBool,
        resume_drops: &AtomicUsize,
        payload_hotlink: &[u8],
        payload_resume: &[u8],
    ) {
        if target == format!("/file/{FID_ONLINE}") {
            let html = format!(
                "<html><body><strong>Downloading :</strong> <a href=\"\">free_demo.bin</a>\
                 File size: <strong>2 MB</strong><div>MD5: {FREE_MD5}</div>\
                 <script>var startTimerUrl = '/download/AjaxStartTimer'; var fid = 101; var secs = 0;</script>\
                 </body></html>"
            );
            send_html(stream, "200 OK", &html);
        } else if target == format!("/file/{FID_HOTLINK}") {
            send_bytes(
                stream,
                "200 OK",
                payload_hotlink,
                &[
                    "Content-Type: application/octet-stream",
                    "Content-Disposition: attachment; filename=\"hotlink_demo.bin\"",
                ],
            );
        } else if target == format!("/file/{FID_REMOVED}") {
            send_html(stream, "404 Not Found", "<h1>404 File not found</h1>");
        } else if target == format!("/file/{FID_PREMIUM}") {
            send_html(
                stream,
                "200 OK",
                "<html><body><strong>Downloading :</strong> <a href=\"\">prem.bin</a>\
                 File size: <strong>1.5 GB</strong>\
                 <div>This file can be downloaded by premium only</div></body></html>",
            );
        } else if target == format!("/file/{FID_ACCOUNT}") {
            send_html(
                stream,
                "200 OK",
                r#"<html><body><strong>Downloading :</strong> <a href="">sub.bin</a>
                <div>The files of this publisher "Creator" can be downloaded only by subscribers.</div></body></html>"#,
            );
        } else if target == format!("/file/{FID_PASSWORD}") {
            send_html(
                stream,
                "200 OK",
                r#"<html><body><strong>Downloading :</strong> <a href="">locked.bin</a>
                <form id="DownloadPasswordForm"><input type="password" name="file_password"></form></body></html>"#,
            );
        } else if target == format!("/file/{FID_RATE}") {
            if rate_recovered.load(Ordering::SeqCst) {
                send_html(
                    stream,
                    "200 OK",
                    "<html><body><strong>Downloading :</strong> <a href=\"\">recovered.bin</a>\
                     File size: <strong>512 KB</strong>\
                     <script>var startTimerUrl = '/download/AjaxStartTimer'; var fid = 102; var secs = 0;</script>\
                     </body></html>",
                );
            } else {
                send_html(
                    stream,
                    "200 OK",
                    "<html><body><strong>Downloading :</strong> <a href=\"\">throttled.bin</a>\
                     <div>You can`t download more than 1 file at a time in free mode.</div></body></html>",
                );
            }
        } else if target == format!("/file/{FID_RESUME}") {
            serve_resumable(stream, range, resume_drops, payload_resume);
        } else {
            send_html(stream, "404 Not Found", "not found");
        }
    }

    fn serve_resumable(
        stream: &mut std::net::TcpStream,
        range: Option<&str>,
        drops: &AtomicUsize,
        payload: &[u8],
    ) {
        let total = payload.len();
        if let Some(hdr) = range
            && let Some(spec) = hdr.split('=').nth(1)
        {
            let mut parts = spec.trim().split('-');
            let start: usize = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            let end: usize = parts
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(total - 1)
                .min(total - 1);
            let slice = &payload[start..=end];
            let header = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Type: application/octet-stream\r\n\
                 Content-Disposition: attachment; filename=\"resume.bin\"\r\n\
                 Accept-Ranges: bytes\r\nETag: \"rg-resume-v1\"\r\n\
                 Content-Range: bytes {start}-{end}/{total}\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n",
                slice.len()
            );
            let _ = stream.write_all(header.as_bytes());
            if start == 0 && slice.len() > 1536 * 1024 && drops.fetch_add(1, Ordering::SeqCst) == 0
            {
                let _ = stream.write_all(&slice[..1536 * 1024]);
            } else {
                let _ = stream.write_all(slice);
            }
            return;
        }
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\n\
             Content-Disposition: attachment; filename=\"resume.bin\"\r\n\
             Accept-Ranges: bytes\r\nETag: \"rg-resume-v1\"\r\n\
             Content-Length: {total}\r\nConnection: close\r\n\r\n"
        );
        let _ = stream.write_all(header.as_bytes());
        let _ = stream.write_all(payload);
    }

    fn send_html(stream: &mut std::net::TcpStream, status: &str, body: &str) {
        let reply = format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(reply.as_bytes());
    }

    fn send_json(stream: &mut std::net::TcpStream, body: &str) {
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(reply.as_bytes());
    }

    fn send_bytes(stream: &mut std::net::TcpStream, status: &str, body: &[u8], extra: &[&str]) {
        let mut header = format!("HTTP/1.1 {status}\r\n");
        for line in extra {
            header.push_str(line);
            header.push_str("\r\n");
        }
        let _ = write!(
            header,
            "Content-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(header.as_bytes());
        let _ = stream.write_all(body);
    }

    struct FreeTimerServer {
        port: u16,
        stop: Arc<AtomicBool>,
        payload: Vec<u8>,
    }

    impl FreeTimerServer {
        fn start(mode: &'static str) -> Self {
            let payload = b"rapidgator-free-timer-verified-bytes-0123456789".to_vec();
            let md5 = if mode == "badmd5" {
                "00000000000000000000000000000000".to_owned()
            } else {
                TIMER_MD5.to_owned()
            };
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            listener.set_nonblocking(true).unwrap();
            let port = listener.local_addr().unwrap().port();
            let stop = Arc::new(AtomicBool::new(false));
            let s = Arc::clone(&stop);
            let p = payload.clone();
            thread::spawn(move || {
                while !s.load(Ordering::SeqCst) {
                    let Ok((mut stream, _)) = listener.accept() else {
                        thread::sleep(Duration::from_millis(5));
                        continue;
                    };
                    stream.set_nonblocking(false).ok();
                    stream.set_read_timeout(Some(Duration::from_secs(2))).ok();
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        continue;
                    }
                    let raw = String::from_utf8_lossy(&buf[..n]);
                    let target = raw
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/");
                    handle_timer_request(&mut stream, target, mode, &md5, &p);
                }
            });
            Self {
                port,
                stop,
                payload,
            }
        }
    }

    impl Drop for FreeTimerServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
        }
    }

    fn handle_timer_request(
        stream: &mut std::net::TcpStream,
        target: &str,
        mode: &str,
        md5: &str,
        payload: &[u8],
    ) {
        if target.starts_with("/file/") {
            let html = format!(
                "<html><body><strong>Downloading :</strong> <a href=\"\">timer_{mode}.bin</a>\
                 File size: <strong>1 KB</strong><div>MD5: {md5}</div>\
                 <script>var startTimerUrl = '/download/AjaxStartTimer'; var fid = 55; var secs = 0;</script>\
                 </body></html>"
            );
            send_html(stream, "200 OK", &html);
        } else if target.starts_with("/download/AjaxStartTimer") {
            send_json(stream, r#"{"state":"started","sid":"s55"}"#);
        } else if target.starts_with("/download/AjaxGetDownloadLink") {
            send_json(stream, r#"{"state":"done"}"#);
        } else if target == "/download/captcha" {
            let body = match mode {
                "captcha" => {
                    "<html><body><form id=\"captchaform\"><div class=\"cf-turnstile\"></div></form></body></html>"
                }
                "htmlerr" => {
                    "<html><body><script>var u = 'http://pr12.rapidgator.net//?r=download/index&session_id=htmlerr';</script></body></html>"
                }
                _ => {
                    "<html><body><script>var u = 'http://pr12.rapidgator.net//?r=download/index&session_id=ok55';</script></body></html>"
                }
            };
            send_html(stream, "200 OK", body);
        } else if mode == "attachment" && target == "//?r=download/index&session_id=ok55" {
            send_bytes(
                stream,
                "200 OK",
                b"<html>failure</html>",
                &["Content-Type: text/html", "Content-Disposition: attachment"],
            );
        } else if target == "//?r=download/index&session_id=ok55" {
            send_bytes(
                stream,
                "200 OK",
                payload,
                &["Content-Type: application/octet-stream"],
            );
        } else if target == "//?r=download/index&session_id=htmlerr" {
            send_html(
                stream,
                "200 OK",
                "<html><body><div>You have reached your hourly downloads limit.</div></body></html>",
            );
        } else {
            send_html(stream, "404 Not Found", "missing");
        }
    }

    fn cli(state: &Path, port: u16, args: &[&str], input: Option<&str>) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_jd-cli"))
            .current_dir(state)
            .env("JD_YTDLP", "/nonexistent/yt-dlp")
            .env("JD_DESKTOP_ERRORS", "1")
            .env(LOOPBACK, port.to_string())
            .arg("--state")
            .arg(state)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        if let Some(text) = input {
            child
                .stdin
                .take()
                .unwrap()
                .write_all(text.as_bytes())
                .unwrap();
        }
        drop(child.stdin.take());
        child.wait_with_output().unwrap()
    }

    fn ok(state: &Path, port: u16, args: &[&str], input: Option<&str>) -> String {
        let out = cli(state, port, args, input);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    #[test]
    fn linkgrabber_expand_preserves_siblings_classifies_restrictions_and_strips_referer() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path();
        let server = FakeServer::start();

        let input = [
            format!("https://rg.to/file/{FID_ONLINE}/orig.bin.html?referer=https://evil.example/leak&utm_source=x"),
            format!("https://rapidgator.asia/file/{FID_HOTLINK}?ref=123"),
            format!("https://rapidgator.net/file/{FID_REMOVED}/gone.zip.html"),
            format!("https://www.rapidgator.net/file/{FID_PREMIUM}/big.zip.html"),
            format!("https://rapidgator.net/file/{FID_ACCOUNT}/sub.zip.html"),
            format!("https://rapidgator.net/file/{FID_PASSWORD}/pw.zip.html"),
            format!("https://rapidgator.net/file/{FID_RATE}/busy.zip.html"),
        ]
        .join("\n");

        let out = cli(
            state,
            server.port,
            &["grab", "-", "--expand", "--json"],
            Some(&input),
        );
        assert!(!out.status.success());

        let listing: Value =
            serde_json::from_str(&ok(state, server.port, &["links", "--json"], None)).unwrap();
        let rows = listing["links"].as_array().unwrap();
        assert_eq!(rows.len(), 7);

        let by_id = |fid: &str| {
            let id = format!("rapidgator.net://{fid}");
            rows.iter()
                .find(|r| r["route"]["id"] == id)
                .unwrap_or_else(|| panic!("missing row for {id}"))
        };

        let online = by_id(FID_ONLINE);
        assert_eq!(online["meta"]["name"], "free_demo.bin");
        assert_eq!(online["meta"]["size"], 2 * 1024 * 1024);
        assert_eq!(online["meta"]["availability"], "online");
        assert_eq!(online["meta"]["reason"], "estimated size");
        assert_eq!(online["meta"]["checksum"]["kind"], "md5");
        assert!(!online["url"].as_str().unwrap().contains("referer"));

        let hotlink = by_id(FID_HOTLINK);
        assert_eq!(hotlink["meta"]["name"], "hotlink_demo.bin");
        assert_eq!(hotlink["meta"]["size"], server.payload_hotlink.len() as u64);
        assert_eq!(hotlink["meta"]["availability"], "online");
        assert!(hotlink["meta"]["reason"].is_null());

        assert_eq!(by_id(FID_REMOVED)["meta"]["availability"], "offline");
        assert_eq!(by_id(FID_REMOVED)["meta"]["restriction"], "removed");
        assert_eq!(by_id(FID_PREMIUM)["meta"]["restriction"], "premium");
        assert_eq!(by_id(FID_ACCOUNT)["meta"]["restriction"], "account");
        assert_eq!(by_id(FID_PASSWORD)["meta"]["restriction"], "password");
        assert_eq!(by_id(FID_RATE)["meta"]["restriction"], "rate_limited");

        for req in server.requests.lock().unwrap().iter() {
            assert!(!req.contains("evil.example"), "leaked referer: {req}");
            assert!(!req.contains("utm_source"), "leaked tracking param: {req}");
        }

        server.rate_recovered.store(true, Ordering::SeqCst);
        ok(
            state,
            server.port,
            &["grab", "-", "--expand", "--json"],
            Some(&format!("https://rg.to/file/{FID_RATE}/busy.zip.html")),
        );
        let after: Value =
            serde_json::from_str(&ok(state, server.port, &["links", "--json"], None)).unwrap();
        let recovered = after["links"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["route"]["id"] == format!("rapidgator.net://{FID_RATE}"))
            .unwrap();
        assert_eq!(recovered["meta"]["availability"], "online");
        assert_eq!(recovered["meta"]["name"], "recovered.bin");
    }

    #[test]
    fn hotlink_download_history_and_interrupted_resume_recover_exact_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state");
        let downloads = dir.path().join("downloads");
        fs::create_dir_all(&state).unwrap();
        fs::create_dir_all(&downloads).unwrap();
        let server = FakeServer::start();

        let hot_out = downloads.join("hot.bin");
        ok(
            &state,
            server.port,
            &[
                "add",
                &format!("https://rg.to/file/{FID_HOTLINK}?referer=https://evil.example/x"),
                "--output",
                hot_out.to_str().unwrap(),
            ],
            None,
        );
        ok(&state, server.port, &["start"], None);
        assert_eq!(fs::read(&hot_out).unwrap(), server.payload_hotlink);

        let history: Value = serde_json::from_str(&ok(
            &state,
            server.port,
            &["history", "--provider", "rapidgator", "--json"],
            None,
        ))
        .unwrap();
        assert_eq!(history["items"].as_array().unwrap().len(), 1);

        let resume_out = downloads.join("resume.bin");
        ok(
            &state,
            server.port,
            &[
                "add",
                &format!("https://rapidgator.net/file/{FID_RESUME}"),
                "--output",
                resume_out.to_str().unwrap(),
            ],
            None,
        );
        let first = cli(&state, server.port, &["start"], None);
        assert!(!first.status.success());
        assert!(!resume_out.exists());
        ok(&state, server.port, &["resume", "2"], None);
        ok(&state, server.port, &["start"], None);
        assert_eq!(fs::read(&resume_out).unwrap(), server.payload_resume);
        assert!(server.requests.lock().unwrap().iter().any(|r| {
            let lower = r.to_ascii_lowercase();
            lower.contains("range: bytes=") && !lower.contains("range: bytes=0-")
        }));
    }

    #[test]
    fn free_timer_md5_verification_and_bad_md5_rejection() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state");
        let downloads = dir.path().join("downloads");
        fs::create_dir_all(&state).unwrap();
        fs::create_dir_all(&downloads).unwrap();

        let ok_server = FreeTimerServer::start("ok");
        let ok_out = downloads.join("free_ok.bin");
        ok(
            &state,
            ok_server.port,
            &[
                "add",
                &format!("https://rapidgator.net/file/{FID_ONLINE}"),
                "--output",
                ok_out.to_str().unwrap(),
            ],
            None,
        );
        ok(&state, ok_server.port, &["start"], None);
        assert_eq!(fs::read(&ok_out).unwrap(), ok_server.payload);

        let bad_server = FreeTimerServer::start("badmd5");
        let bad_out = downloads.join("free_bad.bin");
        ok(
            &state,
            bad_server.port,
            &[
                "add",
                &format!("https://rapidgator.net/file/{FID_BADMD5}"),
                "--output",
                bad_out.to_str().unwrap(),
            ],
            None,
        );
        let bad_res = cli(&state, bad_server.port, &["start"], None);
        assert!(!bad_res.status.success());
        assert!(!bad_out.exists());
    }

    #[test]
    fn one_shot_honors_provider_checks_and_rejects_attached_html() {
        let dir = tempfile::tempdir().unwrap();
        for mode in ["ok", "badmd5", "attachment"] {
            let srv = FreeTimerServer::start(mode);
            let dest = dir.path().join(mode);
            let out = Command::new(env!("CARGO_BIN_EXE_jd-cli"))
                .current_dir(dir.path())
                .env(LOOPBACK, srv.port.to_string())
                .args([
                    "download",
                    &format!("https://rg.to/file/{FID_ONLINE}"),
                    "--output",
                    dest.to_str().unwrap(),
                ])
                .output()
                .unwrap();
            assert_eq!(out.status.success(), mode == "ok", "{mode}");
            assert_eq!(dest.exists(), mode == "ok");
            if mode == "ok" {
                assert_eq!(fs::read(dest).unwrap(), srv.payload);
            }
        }
    }

    #[test]
    fn captcha_html_error_and_rate_limit_exit_codes() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state");
        let downloads = dir.path().join("downloads");
        fs::create_dir_all(&state).unwrap();
        fs::create_dir_all(&downloads).unwrap();

        let cap_server = FreeTimerServer::start("captcha");
        let cap_out = downloads.join("cap.bin");
        let cap_add = cli(
            &state,
            cap_server.port,
            &[
                "add",
                &format!("https://rapidgator.net/file/{FID_CAPTCHA}"),
                "--output",
                cap_out.to_str().unwrap(),
            ],
            None,
        );
        assert_eq!(cap_add.status.code(), Some(89));
        assert!(!cap_out.exists());

        let html_server = FreeTimerServer::start("htmlerr");
        let html_state = dir.path().join("html_state");
        fs::create_dir_all(&html_state).unwrap();
        let html_out = downloads.join("html_err.bin");
        ok(
            &html_state,
            html_server.port,
            &[
                "add",
                &format!("https://rapidgator.net/file/{FID_HTMLERR}"),
                "--output",
                html_out.to_str().unwrap(),
            ],
            None,
        );
        let html_res = cli(&html_state, html_server.port, &["start"], None);
        assert!(!html_res.status.success());
        assert!(!html_out.exists());

        let wait_server = FakeServer::start();
        let rate_res = cli(
            &state,
            wait_server.port,
            &[
                "add",
                &format!("https://rapidgator.net/file/{FID_RATE}"),
                "--output",
                downloads.join("rate.bin").to_str().unwrap(),
            ],
            None,
        );
        assert_eq!(rate_res.status.code(), Some(91));
        assert!(!downloads.join("rate.bin").exists());
    }
}
