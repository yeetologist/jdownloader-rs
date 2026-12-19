#[cfg(test)]
mod tests {
    use serde_json::Value;
    use std::{
        collections::HashMap,
        fmt::Write as _,
        fs,
        io::{Read, Write},
        net::{SocketAddr, TcpListener},
        path::Path,
        process::{Command, Stdio},
        sync::{
            Arc,
            atomic::{AtomicBool, AtomicUsize, Ordering},
        },
        thread,
        time::Duration,
    };
    use tempfile::TempDir;

    type Handler = Arc<
        dyn Fn(&str, &str, &HashMap<String, String>) -> (u16, Vec<(&'static str, String)>, Vec<u8>)
            + Send
            + Sync,
    >;

    const MF_SHA256: &str = "5b011d8e3b7c29b3a0a55ab179e80e7cb10049e9e720b62c6e5b354aff5383c2";
    const MF_SCRAMBLED: &str = "aHR0cHM6Ly9kb3dubG9hZDEwMS5tZWRpYWZpcmUuY29tL29sZHRvay9zeW50aGZpbGUwMDAwMDEvbWZfcGFjay5iaW4=";

    fn spawn_server(handler: Handler) -> (SocketAddr, Arc<AtomicBool>, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            while !flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => serve_one(&mut stream, &handler),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        (addr, stop, handle)
    }

    fn serve_one(stream: &mut std::net::TcpStream, handler: &Handler) {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut buf = [0u8; 8192];
        let n = stream.read(&mut buf).unwrap_or(0);
        if n == 0 {
            return;
        }
        let req = String::from_utf8_lossy(&buf[..n]);
        let mut lines = req.lines();
        let first = lines.next().unwrap_or_default();
        let mut parts = first.split_whitespace();
        let method = parts.next().unwrap_or("GET");
        let target = parts.next().unwrap_or("/");
        let mut headers = HashMap::new();
        for line in lines {
            if line.is_empty() {
                break;
            }
            if let Some((k, v)) = line.split_once(':') {
                headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
            }
        }
        let (status, resp_headers, body) = handler(method, target, &headers);
        let mut out = format!(
            "HTTP/1.1 {status} OK\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        for (k, v) in resp_headers {
            let _ = write!(out, "{k}: {v}\r\n");
        }
        out.push_str("\r\n");
        let _ = stream.write_all(out.as_bytes());
        let _ = stream.write_all(&body);
        let _ = stream.flush();
    }

    fn cli(
        state: &Path,
        args: &[&str],
        stdin: Option<&str>,
        envs: &[(&str, String)],
    ) -> std::process::Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_jd-cli"));
        cmd.current_dir(state)
            .arg("--state")
            .arg(state)
            .args(args)
            .stdin(if stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in envs {
            cmd.env(k, v);
        }
        let mut child = cmd.spawn().unwrap();
        if let Some(text) = stdin {
            child
                .stdin
                .take()
                .unwrap()
                .write_all(text.as_bytes())
                .unwrap();
        }
        child.wait_with_output().unwrap()
    }

    fn serve_range(
        payload: &[u8],
        headers: &HashMap<String, String>,
    ) -> (u16, Vec<(&'static str, String)>, Vec<u8>) {
        if let Some(range) = headers.get("range")
            && let Some(spec) = range.strip_prefix("bytes=")
            && let Some((s, e)) = spec.split_once('-')
        {
            let last = payload.len().saturating_sub(1);
            let start: usize = s.parse().unwrap_or(0);
            let end: usize = e.parse().unwrap_or(last).min(last);
            return (
                206,
                vec![
                    ("Content-Type", "application/octet-stream".into()),
                    ("Accept-Ranges", "bytes".into()),
                    (
                        "Content-Range",
                        format!("bytes {start}-{end}/{}", payload.len()),
                    ),
                ],
                payload[start..=end].to_vec(),
            );
        }
        (
            200,
            vec![
                ("Content-Type", "application/octet-stream".into()),
                ("Accept-Ranges", "bytes".into()),
            ],
            payload.to_vec(),
        )
    }

    fn gd_handler(payload: Vec<u8>, sub_fixed: Arc<AtomicBool>) -> Handler {
        let dl_calls = Arc::new(AtomicUsize::new(0));
        Arc::new(move |method, target, headers| {
            if method == "POST" && target.starts_with("/uc?") {
                let token = if dl_calls.load(Ordering::SeqCst) == 0 {
                    "oldtok"
                } else {
                    "newtok"
                };
                let body = format!(
                    ")]}}'\n{{\"fileName\":\"drive_pack.bin\",\"sizeBytes\":{},\"downloadUrl\":\"https://drive.usercontent.google.com/download?id=SynthDriveFile01&export=download&token={token}\",\"scanResult\":\"CLEAN_FILE\"}}",
                    payload.len()
                );
                return (
                    200,
                    vec![("Content-Type", "application/json".into())],
                    body.into_bytes(),
                );
            }
            if target.starts_with("/download?id=SynthDriveFile01") {
                let n = dl_calls.fetch_add(1, Ordering::SeqCst);
                if target.contains("token=oldtok") {
                    return (
                        403,
                        vec![("Content-Type", "text/html".into())],
                        b"<html>expired</html>".to_vec(),
                    );
                }
                if !target.contains("confirm=t") && n < 2 {
                    let html = r#"<html><body><form id="download-form" action="https://drive.usercontent.google.com/download" method="get"><input type="hidden" name="id" value="SynthDriveFile01"><input type="hidden" name="export" value="download"><input type="hidden" name="confirm" value="t"><input type="hidden" name="token" value="newtok"></form></body></html>"#;
                    return (
                        200,
                        vec![("Content-Type", "text/html".into())],
                        html.as_bytes().to_vec(),
                    );
                }
                return serve_range(&payload, headers);
            }
            gd_folder_reply(target, &sub_fixed)
        })
    }

    fn gd_folder_reply(
        target: &str,
        sub_fixed: &AtomicBool,
    ) -> (u16, Vec<(&'static str, String)>, Vec<u8>) {
        if target.starts_with("/drive/folders/SynthDriveRoot01") {
            let html = r#"<html><head><title>Drive Root - Google Drive</title></head><body>"AIzaSySynthKey123456","AIzaSyOtherVal123456",null</body></html>"#;
            return (
                200,
                vec![("Content-Type", "text/html".into())],
                html.as_bytes().to_vec(),
            );
        }
        if target.starts_with("/drive/folders/SynthDriveSub001") {
            if !sub_fixed.load(Ordering::SeqCst) {
                return (
                    403,
                    vec![("Content-Type", "text/html".into())],
                    b"<html>private</html>".to_vec(),
                );
            }
            let html = r#"<html><head><title>SubFixed - Google Drive</title></head><body>"AIzaSySynthKey123456","AIzaSyOtherVal123456",null</body></html>"#;
            return (
                200,
                vec![("Content-Type", "text/html".into())],
                html.as_bytes().to_vec(),
            );
        }
        if target.starts_with("/drive/v2beta/files") {
            let body = if target.contains("SynthDriveSub001") {
                r#"{"items":[{"kind":"drive#file","id":"SynthDriveFile03","title":"sub.bin","fileSize":"512"}]}"#
            } else if target.contains("pageToken=p2") {
                r#"{"items":[{"kind":"drive#file","id":"SynthDriveFile01","title":"drive_pack.bin","fileSize":"4096","resourceKey":"0-RkSynth"},{"kind":"drive#file","id":"SynthDriveFile02","title":"second.bin","fileSize":"128"}]}"#
            } else {
                r#"{"nextPageToken":"p2","items":[{"kind":"drive#file","id":"SynthDriveFile01","title":"drive_pack.bin","fileSize":"4096","resourceKey":"0-RkSynth"},{"kind":"drive#file","id":"SynthDriveSub001","title":"SubLocked","mimeType":"application/vnd.google-apps.folder"}]}"#
            };
            return (
                200,
                vec![("Content-Type", "application/json".into())],
                body.as_bytes().to_vec(),
            );
        }
        (
            404,
            vec![("Content-Type", "text/html".into())],
            b"not found".to_vec(),
        )
    }

    fn mf_handler(payload: Vec<u8>, sub_fixed: Arc<AtomicBool>) -> Handler {
        let dl_calls = Arc::new(AtomicUsize::new(0));
        Arc::new(move |_method, target, headers| {
            if target.starts_with("/api/1.5/file/get_info.php") {
                let body = format!(
                    r#"{{"response":{{"result":"Success","file_info":{{"quickkey":"synthfile000001","filename":"mf_pack.bin","size":"{}","hash":"{}","privacy":"public","password_protected":"no"}}}}}}"#,
                    payload.len(),
                    MF_SHA256
                );
                return (
                    200,
                    vec![("Content-Type", "application/json".into())],
                    body.into_bytes(),
                );
            }
            if target.starts_with("/file/synthfile000001") {
                let html = if dl_calls.load(Ordering::SeqCst) == 0 {
                    format!(
                        r#"<html><body><div class="passwordPrompt"></div><a data-scrambled-url="{MF_SCRAMBLED}">DL</a></body></html>"#
                    )
                } else {
                    r#"<html><body><a href="https://download101.mediafire.com/newtok/synthfile000001/mf_pack.bin" id="downloadButton">DL</a></body></html>"#.to_owned()
                };
                return (
                    200,
                    vec![("Content-Type", "text/html".into())],
                    html.into_bytes(),
                );
            }
            if target.starts_with("/oldtok/synthfile000001/") {
                dl_calls.fetch_add(1, Ordering::SeqCst);
                return (
                    403,
                    vec![("Content-Type", "text/html".into())],
                    b"<html>expired</html>".to_vec(),
                );
            }
            if target.starts_with("/newtok/synthfile000001/") {
                return serve_range(&payload, headers);
            }
            mf_folder_reply(target, payload.len(), &sub_fixed)
        })
    }

    fn mf_folder_reply(
        target: &str,
        len: usize,
        sub_fixed: &AtomicBool,
    ) -> (u16, Vec<(&'static str, String)>, Vec<u8>) {
        if target.starts_with("/api/1.5/folder/get_info.php") {
            let body = if target.contains("folder_key=subfold123456") {
                if sub_fixed.load(Ordering::SeqCst) {
                    r#"{"response":{"result":"Success","folder_info":{"name":"SubFixed","file_count":"1","folder_count":"0"}}}"#
                } else {
                    r#"{"response":{"result":"Error","error":114,"message":"private"}}"#
                }
            } else {
                r#"{"response":{"result":"Success","folder_info":{"name":"MFRoot","file_count":"2","folder_count":"1"}}}"#
            };
            return (
                200,
                vec![("Content-Type", "application/json".into())],
                body.as_bytes().to_vec(),
            );
        }
        if target.starts_with("/api/1.5/folder/get_content.php") {
            let body = if target.contains("folder_key=subfold123456") {
                r#"{"response":{"result":"Success","folder_content":{"more_chunks":"no","files":[{"quickkey":"synthfile000003","filename":"sub.bin","size":"64","privacy":"public","password_protected":"no"}]}}}"#.to_owned()
            } else if target.contains("content_type=folders") {
                r#"{"response":{"result":"Success","folder_content":{"more_chunks":"no","folders":[{"folderkey":"subfold123456","name":"SubLocked"}]}}}"#.to_owned()
            } else if target.contains("chunk=2") {
                r#"{"response":{"result":"Success","folder_content":{"more_chunks":"no","files":[{"quickkey":"synthfile000001","filename":"mf_pack.bin","size":"3072","privacy":"public"},{"quickkey":"synthfile000002","filename":"second.bin","size":"256","privacy":"public","password_protected":"yes"}]}}}"#.to_owned()
            } else {
                format!(
                    r#"{{"response":{{"result":"Success","folder_content":{{"more_chunks":"yes","files":[{{"quickkey":"synthfile000001","filename":"mf_pack.bin","size":"{len}","hash":"{MF_SHA256}","privacy":"public","password_protected":"no"}}]}}}}}}"#
                )
            };
            return (
                200,
                vec![("Content-Type", "application/json".into())],
                body.into_bytes(),
            );
        }
        (
            404,
            vec![("Content-Type", "text/html".into())],
            b"not found".to_vec(),
        )
    }

    #[test]
    fn googledrive_file_confirm_renewal_resume_and_folder_partial_retry() {
        let payload: Vec<u8> = (0..4096u32).map(|i| (i % 251) as u8).collect();
        let sub_fixed = Arc::new(AtomicBool::new(false));
        let (addr, stop, handle) =
            spawn_server(gd_handler(payload.clone(), Arc::clone(&sub_fixed)));
        let state = TempDir::new().unwrap();
        let out_dir = TempDir::new().unwrap();
        let env = vec![("JD_GOOGLEDRIVE_LOOPBACK_PORT", addr.port().to_string())];

        let grab = cli(
            state.path(),
            &["grab", "-", "--expand", "--json"],
            Some(
                "https://drive.google.com/drive/folders/SynthDriveRoot01?resourcekey=0-RkRoot&usp=sharing\n",
            ),
            &env,
        );
        assert!(!grab.status.success());

        let links = cli(state.path(), &["links", "--json"], None, &env);
        assert!(links.status.success());
        let rows: Value = serde_json::from_slice(&links.stdout).unwrap();
        let arr = rows["links"].as_array().unwrap();
        assert_eq!(arr.len(), 3);
        assert_eq!(arr[0]["route"]["provider"], "google_drive");
        assert_eq!(arr[0]["route"]["id"], "drive.google.com://SynthDriveFile01");
        assert!(
            arr[0]["url"]
                .as_str()
                .unwrap()
                .contains("resourcekey=0-RkSynth")
        );
        assert_eq!(arr[2]["route"]["kind"], "container");
        assert_eq!(arr[2]["meta"]["restriction"], "private");

        assert!(
            cli(state.path(), &["check", "1"], None, &env)
                .status
                .success()
        );
        let target_file = out_dir.path().join("drive_pack.bin");
        assert!(
            cli(
                state.path(),
                &["add-link", "1", "--output", target_file.to_str().unwrap()],
                None,
                &env,
            )
            .status
            .success()
        );
        assert!(cli(state.path(), &["start"], None, &env).status.success());
        assert_eq!(fs::read(&target_file).unwrap(), payload);

        sub_fixed.store(true, Ordering::SeqCst);
        let retry = cli(
            state.path(),
            &["grab", "-", "--expand", "--json"],
            Some("https://drive.google.com/drive/folders/SynthDriveSub001\n"),
            &env,
        );
        assert!(retry.status.success());
        let links2 = cli(state.path(), &["links", "--json"], None, &env);
        let rows2: Value = serde_json::from_slice(&links2.stdout).unwrap();
        assert!(
            rows2["links"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["route"]["id"] == "drive.google.com://SynthDriveFile03")
        );

        stop.store(true, Ordering::Relaxed);
        let _ = handle.join();
    }

    #[test]
    fn mediafire_file_sha256_renewal_and_folder_partial_retry() {
        let payload: Vec<u8> = (0..3072u32).map(|i| ((i * 7) % 253) as u8).collect();
        let sub_fixed = Arc::new(AtomicBool::new(false));
        let (addr, stop, handle) =
            spawn_server(mf_handler(payload.clone(), Arc::clone(&sub_fixed)));
        let state = TempDir::new().unwrap();
        let out_dir = TempDir::new().unwrap();
        let env = vec![("JD_MEDIAFIRE_LOOPBACK_PORT", addr.port().to_string())];

        let grab = cli(
            state.path(),
            &["grab", "-", "--expand", "--json"],
            Some("https://www.mediafire.com/folder/rootmf1234567/MFRoot\n"),
            &env,
        );
        assert!(!grab.status.success());

        let links = cli(state.path(), &["links", "--json"], None, &env);
        assert!(links.status.success());
        let rows: Value = serde_json::from_slice(&links.stdout).unwrap();
        let arr = rows["links"].as_array().unwrap();
        assert_eq!(arr.len(), 3);
        assert_eq!(arr[0]["route"]["provider"], "mediafire");
        assert_eq!(arr[0]["route"]["id"], "mediafire.com://synthfile000001");
        assert_eq!(arr[1]["meta"]["restriction"], "password");
        assert_eq!(arr[2]["meta"]["restriction"], "removed");

        assert!(
            cli(state.path(), &["check", "1"], None, &env)
                .status
                .success()
        );
        let target_file = out_dir.path().join("mf_pack.bin");
        assert!(
            cli(
                state.path(),
                &["add-link", "1", "--output", target_file.to_str().unwrap()],
                None,
                &env,
            )
            .status
            .success()
        );
        assert!(cli(state.path(), &["start"], None, &env).status.success());
        assert_eq!(fs::read(&target_file).unwrap(), payload);

        sub_fixed.store(true, Ordering::SeqCst);
        let retry = cli(
            state.path(),
            &["grab", "-", "--expand", "--json"],
            Some("https://mfi.re/?subfold123456\n"),
            &env,
        );
        assert!(retry.status.success());
        let links2 = cli(state.path(), &["links", "--json"], None, &env);
        let rows2: Value = serde_json::from_slice(&links2.stdout).unwrap();
        assert!(
            rows2["links"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["route"]["id"] == "mediafire.com://synthfile000003")
        );

        stop.store(true, Ordering::Relaxed);
        let _ = handle.join();
    }

    #[test]
    fn cloud_restrictions_never_save_html_and_report_diagnostics() {
        let (gd_addr, gd_stop, gd_handle) = spawn_server(Arc::new(|method, target, _| {
            if method == "POST" && target.starts_with("/uc?") {
                if target.contains("SynthQuota0001") {
                    return (
                        200,
                        vec![("Content-Type", "application/json".into())],
                        br#")]}'
{"fileName":"quota.bin","sizeBytes":100,"scanResult":"ERROR","disposition":"QUOTA_EXCEEDED"}"#
                            .to_vec(),
                    );
                }
                if target.contains("SynthCap000001") {
                    return (
                        429,
                        vec![("Content-Type", "text/html".into())],
                        b"<html><div class='g-recaptcha'></div></html>".to_vec(),
                    );
                }
            }
            (
                404,
                vec![("Content-Type", "text/html".into())],
                b"<html>404</html>".to_vec(),
            )
        }));

        let (mf_addr, mf_stop, mf_handle) = spawn_server(Arc::new(|_, target, _| {
            if target.starts_with("/api/1.5/file/get_info.php") {
                return (
                    200,
                    vec![("Content-Type", "application/json".into())],
                    br#"{"response":{"result":"Success","file_info":{"quickkey":"synthmal0000001","filename":"bad.bin","size":"100","privacy":"public","password_protected":"no"}}}"#.to_vec(),
                );
            }
            if target.starts_with("/file/synthmal0000001") {
                return (
                    200,
                    vec![("Content-Type", "text/html".into())],
                    b"<html><div class=\"MalwareAdvisory\">flagged</div></html>".to_vec(),
                );
            }
            (
                404,
                vec![("Content-Type", "text/html".into())],
                b"<html>404</html>".to_vec(),
            )
        }));

        let state = TempDir::new().unwrap();
        let out_dir = TempDir::new().unwrap();
        let env = vec![
            ("JD_GOOGLEDRIVE_LOOPBACK_PORT", gd_addr.port().to_string()),
            ("JD_MEDIAFIRE_LOOPBACK_PORT", mf_addr.port().to_string()),
        ];

        for (url, name) in [
            (
                "https://drive.google.com/file/d/SynthQuota0001/view",
                "quota.bin",
            ),
            (
                "https://drive.google.com/file/d/SynthCap000001/view",
                "cap.bin",
            ),
            (
                "https://www.mediafire.com/file/synthmal0000001/bad.bin",
                "bad.bin",
            ),
        ] {
            let out = out_dir.path().join(name);
            let res = cli(
                state.path(),
                &["add", url, "--output", out.to_str().unwrap()],
                None,
                &env,
            );
            assert!(!res.status.success());
            assert!(!out.exists());
        }

        gd_stop.store(true, Ordering::Relaxed);
        mf_stop.store(true, Ordering::Relaxed);
        let _ = gd_handle.join();
        let _ = mf_handle.join();
    }

    #[test]
    fn cloud_open_redirect_and_mediafire_multi_id_expand() {
        let (gd_addr, gd_stop, gd_handle) = spawn_server(Arc::new(|method, target, _| {
            if target.starts_with("/open?id=SynthOpen00001") {
                return (
                    302,
                    vec![(
                        "Location",
                        "https://drive.google.com/file/d/SynthOpenFile1/view".into(),
                    )],
                    Vec::new(),
                );
            }
            if method == "POST" && target.starts_with("/uc?") {
                return (
                    200,
                    vec![("Content-Type", "application/json".into())],
                    br#")]}'
{"fileName":"opened.bin","sizeBytes":64,"downloadUrl":"https://drive.usercontent.google.com/download?id=SynthOpenFile1","scanResult":"CLEAN_FILE"}"#.to_vec(),
                );
            }
            (
                404,
                vec![("Content-Type", "text/html".into())],
                b"404".to_vec(),
            )
        }));

        let (mf_addr, mf_stop, mf_handle) = spawn_server(Arc::new(|_, target, _| {
            if target.starts_with("/api/1.5/file/get_info.php") {
                let body = if target.contains("quick_key=multifile000001") {
                    r#"{"response":{"result":"Success","file_info":{"quickkey":"multifile000001","filename":"one.bin","size":"32","privacy":"public","password_protected":"no"}}}"#
                } else {
                    r#"{"response":{"result":"Success","file_info":{"quickkey":"multifile000002","filename":"two.bin","size":"48","privacy":"public","password_protected":"no"}}}"#
                };
                return (
                    200,
                    vec![("Content-Type", "application/json".into())],
                    body.as_bytes().to_vec(),
                );
            }
            (
                404,
                vec![("Content-Type", "text/html".into())],
                b"404".to_vec(),
            )
        }));

        let state = TempDir::new().unwrap();
        let env = vec![
            ("JD_GOOGLEDRIVE_LOOPBACK_PORT", gd_addr.port().to_string()),
            ("JD_MEDIAFIRE_LOOPBACK_PORT", mf_addr.port().to_string()),
        ];
        let grab = cli(
            state.path(),
            &["grab", "-", "--expand", "--json"],
            Some(
                "https://drive.google.com/open?id=SynthOpen00001\nhttps://www.mediafire.com/folder/multifile000001,multifile000002/shared\n",
            ),
            &env,
        );
        assert!(grab.status.success());

        let links = cli(state.path(), &["links", "--json"], None, &env);
        let rows: Value = serde_json::from_slice(&links.stdout).unwrap();
        let arr = rows["links"].as_array().unwrap();
        assert_eq!(arr.len(), 3);
        assert_eq!(arr[0]["route"]["id"], "drive.google.com://SynthOpenFile1");
        assert_eq!(arr[1]["route"]["id"], "mediafire.com://multifile000001");
        assert_eq!(arr[2]["route"]["id"], "mediafire.com://multifile000002");

        gd_stop.store(true, Ordering::Relaxed);
        mf_stop.store(true, Ordering::Relaxed);
        let _ = gd_handle.join();
        let _ = mf_handle.join();
    }
}
