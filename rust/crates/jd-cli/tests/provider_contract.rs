#[path = "../../jd-download/tests/support/provider_cases.rs"]
mod cases;

#[cfg(test)]
mod contract {
    use super::cases::{CASES, PASSIVE_MEDIA, UNKNOWN};
    use serde_json::Value;
    use std::{
        fs,
        io::{Read, Write},
        net::{Ipv4Addr, TcpListener},
        path::Path,
        process::{Command, Output, Stdio},
        sync::{
            Arc,
            atomic::{AtomicBool, AtomicUsize, Ordering},
        },
        thread,
        time::Duration,
    };

    const LOOPBACK: &str = "JD_CYBERFILE_LOOPBACK_PORT";

    struct Server {
        port: u16,
        hits: Arc<AtomicUsize>,
        stop: Arc<AtomicBool>,
    }

    impl Server {
        fn start(status: &'static str) -> Self {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            listener.set_nonblocking(true).unwrap();
            let port = listener.local_addr().unwrap().port();
            let hits = Arc::new(AtomicUsize::new(0));
            let stop = Arc::new(AtomicBool::new(false));
            let (h, s) = (Arc::clone(&hits), Arc::clone(&stop));
            thread::spawn(move || {
                while !s.load(Ordering::SeqCst) {
                    let Ok((mut stream, _)) = listener.accept() else {
                        thread::sleep(Duration::from_millis(5));
                        continue;
                    };
                    h.fetch_add(1, Ordering::SeqCst);
                    stream.set_nonblocking(false).ok();
                    stream.set_read_timeout(Some(Duration::from_secs(2))).ok();
                    let mut buf = [0u8; 4096];
                    let _ = stream.read(&mut buf);
                    let reply = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                    let _ = stream.write_all(reply.as_bytes());
                }
            });
            Self { port, hits, stop }
        }

        fn hits(&self) -> usize {
            self.hits.load(Ordering::SeqCst)
        }
    }

    impl Drop for Server {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
        }
    }

    fn cli(state: &Path, port: u16, args: &[&str], input: Option<&str>) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_jd-cli"))
            .current_dir(state)
            .env("JD_YTDLP", "/nonexistent/yt-dlp")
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

    fn rows(state: &Path, port: u16) -> Vec<Value> {
        let listing: Value =
            serde_json::from_str(&ok(state, port, &["links", "--json"], None)).unwrap();
        listing["links"].as_array().unwrap().clone()
    }

    fn by_id<'a>(rows: &'a [Value], id: &str) -> Vec<&'a Value> {
        rows.iter().filter(|r| r["route"]["id"] == id).collect()
    }

    #[test]
    fn offline_add_routes_every_case_through_links_json_without_network() {
        let dir = tempfile::tempdir().unwrap();
        let server = Server::start("404 Not Found");
        let mut input: Vec<&str> = Vec::new();
        for case in CASES {
            input.extend(case.files.iter().chain(case.containers).map(|(u, _)| *u));
            input.extend(case.invalid);
        }
        input.extend(UNKNOWN);
        input.extend(PASSIVE_MEDIA);
        ok(
            dir.path(),
            server.port,
            &["grab", "-", "--json"],
            Some(&input.join("\n")),
        );
        let rows = rows(dir.path(), server.port);
        let mut expected = 0;
        for case in CASES {
            for (raw, id) in case.files.iter().chain(case.containers) {
                let found = by_id(&rows, id);
                assert_eq!(found.len(), 1, "{raw}");
                let route = &found[0]["route"];
                assert_eq!(route["provider"], case.provider, "{raw}");
                assert_eq!(route["backend"], "native", "{raw}");
                let kind = if case.files.iter().any(|(u, _)| u == raw) {
                    "file"
                } else {
                    "container"
                };
                assert_eq!(route["kind"], kind, "{raw}");
                assert!(
                    route["explain"].as_str().unwrap().contains(case.java),
                    "{raw}"
                );
                expected += 1;
            }
        }
        let native = rows
            .iter()
            .filter(|r| r["route"]["backend"] == "native")
            .count();
        assert_eq!(
            native, expected,
            "invalid or lookalike links became native rows"
        );
        for raw in UNKNOWN {
            let row = rows.iter().find(|r| r["url"] == *raw).unwrap();
            assert_eq!(row["route"]["provider"], "direct", "{raw}");
            assert!(row["route"]["id"].is_null(), "{raw}");
        }
        assert!(rows.iter().all(|r| r["route"]["backend"] != "media"));
        assert_eq!(server.hits(), 0, "offline add contacted a provider");
    }

    #[test]
    fn aliases_dedupe_across_repeat_add_and_folder_watch_while_distinct_links_stay() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path();
        let server = Server::start("404 Not Found");
        let first: Vec<&str> = CASES
            .iter()
            .flat_map(|c| c.aliases.iter().map(|p| p.0))
            .collect();
        let second: Vec<&str> = CASES
            .iter()
            .flat_map(|c| c.aliases.iter().map(|p| p.1))
            .collect();
        ok(state, server.port, &["grab", "-"], Some(&first.join("\n")));
        let base = rows(state, server.port).len();
        assert_eq!(base, first.len());
        ok(state, server.port, &["grab", "-"], Some(&second.join("\n")));
        assert_eq!(
            rows(state, server.port).len(),
            base,
            "alias re-add added rows"
        );
        let watch = state.join("watch");
        fs::create_dir_all(&watch).unwrap();
        let root = watch.to_str().unwrap();
        ok(
            state,
            server.port,
            &["watch", "add", root, "--stability", "0"],
            None,
        );
        fs::write(watch.join("aliases.txt"), second.join("\n")).unwrap();
        ok(
            state,
            server.port,
            &["watch", "scan", "--root", "1", "--json"],
            None,
        );
        assert_eq!(
            rows(state, server.port).len(),
            base,
            "Folder Watch re-added an alias"
        );
        let distinct: Vec<&str> = CASES
            .iter()
            .flat_map(|c| c.distinct.iter().flat_map(|(a, b)| [*a, *b]))
            .collect();
        ok(
            state,
            server.port,
            &["grab", "-"],
            Some(&distinct.join("\n")),
        );
        assert_eq!(rows(state, server.port).len(), base + distinct.len());
        assert_eq!(server.hits(), 0);
    }

    #[test]
    fn failed_container_keeps_a_typed_row_beside_good_rows_and_retries_independently() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path();
        let server = Server::start("404 Not Found");
        let case = CASES.iter().find(|c| c.provider == "cyberfile").unwrap();
        let (folder, folder_id) = case.containers[0];
        let input = [folder, case.files[0].0, UNKNOWN[0]].join("\n");
        for attempt in 0..2 {
            let out = cli(
                state,
                server.port,
                &["grab", "-", "--expand", "--json"],
                Some(&input),
            );
            assert!(
                !out.status.success(),
                "attempt {attempt} hid the partial failure"
            );
            let stdout = String::from_utf8(out.stdout).unwrap();
            let batch: Value = serde_json::from_str(stdout.lines().last().unwrap()).unwrap();
            assert_eq!(batch["failures"].as_array().unwrap().len(), 1);
            let rows = rows(state, server.port);
            assert_eq!(rows.len(), 3, "attempt {attempt}");
            let failed = by_id(&rows, folder_id);
            assert_eq!(failed.len(), 1);
            let meta = &failed[0]["meta"];
            assert_eq!(meta["availability"], "error");
            assert_eq!(meta["restriction"], "removed");
            assert_eq!(failed[0]["route"]["kind"], "container");
            assert_eq!(by_id(&rows, case.files[0].1).len(), 1);
            assert!(rows.iter().any(|r| r["url"] == UNKNOWN[0]));
        }
        assert!(server.hits() >= 2);
    }

    #[test]
    fn provider_limits_and_diagnostics_explain_routing() {
        let dir = tempfile::tempdir().unwrap();
        let state = &dir.path().join("state");
        fs::create_dir_all(state).unwrap();
        let server = Server::start("404 Not Found");
        let port = server.port;
        ok(
            state,
            port,
            &[
                "profile",
                "save",
                "Max",
                "--connections",
                "20",
                "--per-host",
                "40",
            ],
            None,
        );
        ok(state, port, &["profile", "activate", "Max"], None);
        for case in CASES {
            for (raw, _) in case.files {
                let resolved: Value = serde_json::from_str(&ok(
                    state,
                    port,
                    &["profile", "resolve", raw, "--json"],
                    None,
                ))
                .unwrap();
                assert_eq!(resolved["effective_connections"], case.max_chunks, "{raw}");
            }
        }
        let direct = format!("http://127.0.0.1:{port}/synthetic.bin");
        let downloads = dir.path().join("downloads");
        fs::create_dir_all(&downloads).unwrap();
        let out = downloads.join("out.bin");
        ok(
            state,
            port,
            &["add", &direct, "--output", out.to_str().unwrap()],
            None,
        );
        assert!(!cli(state, port, &["start"], None).status.success());
        let summary: Value =
            serde_json::from_str(&ok(state, port, &["troubleshoot", "--json"], None)).unwrap();
        let items = summary["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert!(items[0]["routing"].as_str().unwrap().contains("DirectHTTP"));
        assert!(!out.exists());
    }
}
