#[cfg(test)]
mod flows {
    use serde_json::Value;
    use std::{
        fs,
        io::Write,
        path::Path,
        process::{Command, Output, Stdio},
    };

    const SHARE: &str = "https://gofile.io/d/Synth21";

    fn cli(state: &Path, cwd: &Path, args: &[&str], input: Option<&str>) -> Output {
        cli_with(state, cwd, args, input, Path::new("/nonexistent/yt-dlp"))
    }

    fn cli_with(
        state: &Path,
        cwd: &Path,
        args: &[&str],
        input: Option<&str>,
        ytdlp: &Path,
    ) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_jd-cli"))
            .current_dir(cwd)
            .env("JD_YTDLP", ytdlp)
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

    fn name(i: u64) -> String {
        match i {
            20 => "clip-20.mkv".into(),
            21 => "notes-21.zip".into(),
            _ => format!("clip-{i:02}.mp4"),
        }
    }

    fn listing() -> String {
        let children: Vec<String> = (1..=21u64)
            .map(|i| {
                format!(
                    "\"f{i:02}\":{{\"type\":\"file\",\"id\":\"f{i:02}\",\"name\":\"{n}\",\"size\":{s},\"md5\":\"{m:032x}\",\"link\":\"https://store1.gofile.io/download/web/f{i:02}/{n}\"}}",
                    n = name(i),
                    s = 6_000_000_000 + i * 123_456_789,
                    m = i * 0x1111
                )
            })
            .collect();
        format!(
            "{{\"status\":\"ok\",\"data\":{{\"type\":\"folder\",\"canAccess\":true,\"code\":\"Synth21\",\"name\":\"Synthetic Pack 21\",\"children\":{{{}}}}}}}",
            children.join(",")
        )
    }

    fn java_rows() -> Vec<String> {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/javafirst.txt");
        fs::read_to_string(fixture)
            .unwrap()
            .lines()
            .filter_map(|l| l.strip_prefix("GofileListingCases Synth21 "))
            .map(str::to_owned)
            .collect()
    }

    fn listed(state: &Path, cwd: &Path) -> Value {
        let out = cli(state, cwd, &["links", "--json"], None);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn rust_rows(listing: &Value) -> Vec<String> {
        let mut total = 0u64;
        let mut online = 0;
        let links = listing["links"].as_array().unwrap();
        let mut rows: Vec<String> = links
            .iter()
            .map(|row| {
                let meta = &row["meta"];
                let size = meta["size"].as_u64().unwrap();
                total += size;
                let available = if meta["availability"] == "online" {
                    online += 1;
                    "TRUE"
                } else {
                    "UNCHECKED"
                };
                let variant = meta["variant"].as_str().map_or("-", |_| "ORIGINAL");
                format!(
                    "name={} size={size} md5={} available={available} path={} package={} active={variant}",
                    meta["name"].as_str().unwrap(),
                    meta["checksum"]["hex"].as_str().unwrap(),
                    row["folder"].as_str().unwrap(),
                    meta["package"].as_str().unwrap(),
                )
            })
            .collect();
        rows.sort();
        rows.push(format!(
            "total count={} bytes={total} online={online}/{}",
            links.len(),
            links.len()
        ));
        rows
    }

    fn without_conversions(row: &str) -> String {
        row.split(' ')
            .filter(|field| !field.starts_with("variants="))
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn saved_gofile_listing_matches_java_crawler_metadata_and_survives_restart() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state");
        let downloads = dir.path().join("downloads");
        fs::create_dir_all(&downloads).unwrap();
        let saved = dir.path().join("listing.json");
        fs::write(&saved, listing()).unwrap();
        let saved = saved.to_str().unwrap();
        let args = ["grab", saved, "--base", SHARE, "--json"];
        let out = cli(&state, &downloads, &args, None);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let text = String::from_utf8_lossy(&out.stdout);
        let batch: Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
        assert_eq!(batch["added"], 21);
        assert_eq!(batch["folders"][0]["files"], 21);
        assert_eq!(batch["failures"].as_array().unwrap().len(), 0);
        let java: Vec<String> = java_rows().iter().map(|r| without_conversions(r)).collect();
        assert_eq!(java.len(), 22);
        let listing = listed(&state, &downloads);
        assert_eq!(rust_rows(&listing), java);
        assert_eq!(listing["links"][0]["meta"]["source"], SHARE);
        assert!(!listing.to_string().contains("store1.gofile.io"));
        let again = cli(&state, &downloads, &args, None);
        let batch: Value = serde_json::from_str(
            String::from_utf8_lossy(&again.stdout)
                .lines()
                .last()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            (batch["added"].as_u64(), batch["refreshed"].as_u64()),
            (Some(0), Some(21))
        );
        assert_eq!(rust_rows(&listed(&state, &downloads)), java);
        assert_eq!(
            fs::read_dir(&downloads).unwrap().count(),
            0,
            "adding links must not create files"
        );
        let queued = cli(&state, &downloads, &["add-links", "2-3"], None);
        assert!(
            queued.status.success(),
            "{}",
            String::from_utf8_lossy(&queued.stderr)
        );
        let jobs =
            String::from_utf8_lossy(&cli(&state, &downloads, &["list"], None).stdout).into_owned();
        assert_eq!(jobs.lines().count(), 2);
        assert!(jobs.contains("Synthetic Pack 21/clip-02.mp4"), "{jobs}");
        assert!(jobs.contains("Synthetic Pack 21/clip-03.mp4"), "{jobs}");
        assert_eq!(
            listed(&state, &downloads)["links"]
                .as_array()
                .unwrap()
                .len(),
            21
        );
    }

    #[test]
    fn saved_listing_keeps_subfolders_as_expandable_rows_and_offline_grab_stays_offline() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state");
        let body = r#"{"status":"ok","data":{"type":"folder","code":"Nest1","name":"Outer","children":{"a":{"type":"file","id":"a","name":"a.bin","size":3,"link":"https://store1.gofile.io/download/web/a/a.bin"},"s":{"type":"folder","code":"Sub2","name":"Inner"}}}}"#;
        let saved = dir.path().join("nest.json");
        fs::write(&saved, body).unwrap();
        let args = [
            "grab",
            saved.to_str().unwrap(),
            "--base",
            "https://gofile.io/d/Nest1",
        ];
        assert!(cli(&state, dir.path(), &args, None).status.success());
        let listing = listed(&state, dir.path());
        let links = listing["links"].as_array().unwrap();
        assert_eq!(links.len(), 2);
        assert_eq!(links[1]["url"], "https://gofile.io/d/Sub2");
        assert_eq!(links[1]["meta"]["package"], "Outer/Inner");
        assert!(
            links[1]["meta"]["reason"]
                .as_str()
                .unwrap()
                .contains("Expand folder")
        );
        let queued = cli(&state, dir.path(), &["add-links", "2"], None);
        assert!(!queued.status.success());
        assert!(
            String::from_utf8_lossy(&cli(&state, dir.path(), &["list"], None).stdout).is_empty()
        );
        let offline = cli(
            &state,
            dir.path(),
            &["grab", "-", "--json"],
            Some(
                "https://gofile.io/d/Other9 https://www.youtube.com/watch?v=abc https://a.test/x.zip",
            ),
        );
        assert!(offline.status.success());
        let batch: Value = serde_json::from_str(
            String::from_utf8_lossy(&offline.stdout)
                .lines()
                .last()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(batch["added"], 2);
        assert_eq!(batch["media_offline_skipped"], 1);
        let removed = cli(&state, dir.path(), &["remove-links", "1"], None);
        assert!(removed.status.success());
        let listing = listed(&state, dir.path());
        assert_eq!(listing["links"][0]["url"], "https://gofile.io/d/Sub2");
        assert_eq!(listing["links"][0]["meta"]["package"], "Outer/Inner");
    }

    const FAKE_YTDLP: &str = r#"#!/bin/sh
    for a in "$@"; do last="$a"; done
    case "$1" in --version) echo 2025.01.15; exit 0;; esac
    echo "$last" >> "$(dirname "$0")/calls"
    case "$last" in
      *playlist*)
        echo '{"_type":"playlist","id":"PL2","title":"Synthetic List","extractor_key":"Synthetic","entries":[{"id":"m2","title":"Two","url":"https://media.example.test/watch?v=m2","ie_key":"Synthetic"},{"id":"m3","title":"Three","url":"https://media.example.test/watch?v=m3","ie_key":"Synthetic"}]}';;
      *broken*) echo "ERROR: synthetic failure" >&2; exit 1;;
      *)
        id=$(echo "$last" | sed 's/.*v=\([a-z0-9]*\).*/\1/')
        echo "{\"id\":\"$id\",\"title\":\"Clip $id\",\"extractor_key\":\"Synthetic\",\"webpage_url\":\"https://media.example.test/watch?v=$id\",\"duration\":95,\"ext\":\"mp4\",\"formats\":[{\"format_id\":\"18\",\"ext\":\"mp4\",\"height\":720,\"filesize\":2097152}]}";;
    esac
    "#;

    fn fake_ytdlp(dir: &Path) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("yt-dlp");
        fs::write(&path, FAKE_YTDLP).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        path
    }

    fn batch(out: &Output) -> Value {
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_str(String::from_utf8_lossy(&out.stdout).lines().last().unwrap()).unwrap()
    }

    #[test]
    fn mixed_native_and_media_links_share_one_add_and_queue_without_downloading() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state");
        let downloads = dir.path().join("downloads");
        fs::create_dir_all(&downloads).unwrap();
        let tool = fake_ytdlp(dir.path());
        let input = "https://a.test/plain.zip\nhttps://media.example.test/watch?v=m1\nhttps://media.example.test/watch?v=m1&list=PL1 https://media.example.test/playlist?list=PL2 https://media.example.test/watch?v=broken";
        let run =
            |args: &[&str], input: Option<&str>| cli_with(&state, &downloads, args, input, &tool);
        let summary = batch(&run(&["grab", "-", "--expand", "--json"], Some(input)));
        assert_eq!(summary["added"], 1);
        assert_eq!(summary["media_added"], 3);
        assert_eq!(summary["media_failed"], 1);
        assert_eq!(summary["duplicates"], 1);
        assert!(summary["failures"][0]["reason"].as_str().unwrap().len() > 3);
        let calls = fs::read_to_string(dir.path().join("calls")).unwrap();
        assert!(!calls.contains("a.test"), "native links never reach yt-dlp");
        let listing = listed_with(&run);
        assert_eq!(listing["links"].as_array().unwrap().len(), 1);
        let media = listing["media"].as_array().unwrap();
        assert_eq!(media.len(), 4);
        assert_eq!(media[0]["meta"]["name"], "Clip m1.mp4");
        assert_eq!(media[0]["meta"]["availability"], "online");
        assert_eq!(media[0]["meta"]["media"]["max_height"], 720);
        assert_eq!(media[1]["meta"]["package"], "Synthetic List");
        assert_eq!(media[1]["meta"]["availability"], "unknown");
        assert_eq!(media[3]["meta"]["availability"], "error");
        let set = run(
            &[
                "media-items",
                "set",
                "1",
                "--quality",
                "720p",
                "--audio",
                "mp3_192",
            ],
            None,
        );
        assert!(set.status.success());
        let listing = listed_with(&run);
        assert_eq!(listing["media"][0]["meta"]["variant"], "720p + mp3_192");
        assert!(
            !run(&["media-items", "set", "1", "--quality", "bogus"], None)
                .status
                .success()
        );
        let queued = run(&["media-items", "queue", "1"], None);
        assert!(
            queued.status.success(),
            "{}",
            String::from_utf8_lossy(&queued.stderr)
        );
        let failed = run(&["media-items", "queue", "4"], None);
        assert!(!failed.status.success());
        let listing = listed_with(&run);
        assert_eq!(listing["media"].as_array().unwrap().len(), 3);
        let jobs = String::from_utf8_lossy(&run(&["list"], None).stdout).into_owned();
        assert_eq!(jobs.lines().count(), 1, "{jobs}");
        assert_eq!(fs::read_dir(&downloads).unwrap().count(), 0);
        assert!(
            run(&["media-items", "remove", "all"], None)
                .status
                .success()
        );
        assert_eq!(listed_with(&run)["media"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn missing_media_tools_give_per_item_errors_without_blocking_native_links() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state");
        let input = "https://media.example.test/watch?v=m9 https://b.test/keep.bin";
        let summary = batch(&cli(
            &state,
            dir.path(),
            &["grab", "-", "--expand", "--json"],
            Some(input),
        ));
        assert_eq!(summary["added"], 1);
        assert_eq!(summary["media_failed"], 1);
        assert!(
            summary["failures"][0]["reason"]
                .as_str()
                .unwrap()
                .contains("Settings")
        );
        let listing = listed(&state, dir.path());
        assert_eq!(listing["links"][0]["url"], "https://b.test/keep.bin");
        assert_eq!(listing["media"][0]["meta"]["availability"], "error");
        let tool = fake_ytdlp(dir.path());
        let retry = batch(&cli_with(
            &state,
            dir.path(),
            &["media-items", "retry", "1"],
            None,
            &tool,
        ));
        assert_eq!(retry["media_added"], 1);
        let listing = listed(&state, dir.path());
        let media = listing["media"].as_array().unwrap();
        assert_eq!(media.len(), 1);
        assert_eq!(media[0]["meta"]["availability"], "online");
    }

    fn listed_with(run: &dyn Fn(&[&str], Option<&str>) -> Output) -> Value {
        let out = run(&["links", "--json"], None);
        assert!(out.status.success());
        serde_json::from_slice(&out.stdout).unwrap()
    }
}
