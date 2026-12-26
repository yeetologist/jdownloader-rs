use super::{crawl::crawl, file::check_with, *};
use crate::hostweb::tape::Tape;
use http::HeaderMap;
use jd_form::cancel::CancelToken;
use serde_json::Value;
use std::{collections::BTreeSet, io::Read, path::PathBuf};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/xfs")
}

fn replay_check(tape: &Tape) {
    let input = Url::parse(&tape.file.input).unwrap();
    let info = check_with(tape, &input, &CancelToken::default())
        .unwrap_or_else(|e| panic!("check failed: {e}"));
    tape.verify().unwrap_or_else(|e| panic!("{e}"));
    let out = &tape.file.outcome;
    assert_eq!(out["kind"], "checked");
    assert_eq!(out["available"], "TRUE");
    assert!(info.available);
    assert_eq!(info.name.as_deref(), out["filename"].as_str());
    let expected_size = out["size"].as_i64().and_then(|v| u64::try_from(v).ok());
    assert_eq!(info.size, expected_size);
    assert_eq!(link_id(&input).as_deref(), out["link_id"].as_str());
}

fn replay_resolve(tape: &Tape) {
    let input = Url::parse(&tape.file.input).unwrap();
    let out = &tape.file.outcome;
    match out["kind"].as_str().unwrap() {
        "resolved" => {
            let file = File::open(tape, &input, &CancelToken::default())
                .unwrap_or_else(|e| panic!("open failed: {e}"));
            assert_eq!(
                file.current.lock().unwrap().as_str(),
                out["url"].as_str().unwrap()
            );
            assert_eq!(file.name(), out["filename"].as_str());
            assert_eq!(file.resumable(), out["resume"].as_bool().unwrap());
            let chunks = out["chunks"].as_i64().unwrap();
            assert_eq!(file.max_chunks(8) == 1, chunks == 1);
            let mut resp = file
                .fetch(tape, &HeaderMap::new())
                .unwrap_or_else(|e| panic!("fetch failed: {e}"));
            let mut bytes = Vec::new();
            resp.body_mut().read_to_end(&mut bytes).unwrap();
            let expected_len = tape
                .file
                .steps
                .last()
                .and_then(|s| s.response.body_media_len)
                .unwrap();
            assert_eq!(bytes.len(), expected_len);
            tape.verify().unwrap_or_else(|e| panic!("{e}"));
        }
        "error" => {
            let err = File::open(tape, &input, &CancelToken::default()).unwrap_err();
            tape.verify().unwrap_or_else(|e| panic!("{e}"));
            assert_error_outcome(err, out);
        }
        other => panic!("unexpected resolve outcome kind {other}"),
    }
}

fn assert_error_outcome(err: Error, out: &Value) {
    let category = out["category"].as_str().unwrap();
    match category {
        "password" => assert_eq!(err, Error::Password),
        "captcha" => assert_eq!(err, Error::Captcha),
        "rate_limited" => {
            let expected_secs = out["retry_ms"].as_u64().unwrap() / 1000;
            assert_eq!(err, Error::RateLimited(expected_secs));
        }
        "offline" => assert_eq!(err, Error::Missing),
        "premium" => assert_eq!(err, Error::Premium),
        "plugin_error" | "unsupported" => assert_eq!(err, Error::Unsupported),
        other => panic!("unhandled error category {other}: got {err:?}"),
    }
}

fn replay_crawl(tape: &Tape) {
    let input = Url::parse(&tape.file.input).unwrap();
    let got = crawl(tape, &input, &CancelToken::default())
        .unwrap_or_else(|e| panic!("crawl failed: {e}"));
    tape.verify().unwrap_or_else(|e| panic!("{e}"));
    assert!(got.failures.is_empty() && !got.truncated);
    let out = &tape.file.outcome;
    assert_eq!(out["kind"], "crawled");
    let expected = out["items"].as_array().unwrap();
    assert_eq!(got.entries.len(), expected.len());
    for (entry, item) in got.entries.iter().zip(expected.iter()) {
        assert_eq!(
            entry.stored.as_str(),
            canonical(&Url::parse(item["url"].as_str().unwrap()).unwrap())
                .unwrap()
                .as_str()
        );
        assert_eq!(entry.name.as_deref(), item["name"].as_str());
        let expected_size = item["size"].as_i64().and_then(|v| u64::try_from(v).ok());
        assert_eq!(entry.size, expected_size);
        assert_eq!(entry.folder.join("/"), item["package"].as_str().unwrap());
    }
}

fn run_case(name: &str) {
    let mut tape = Tape::load(dir(), name).unwrap_or_else(|e| panic!("{e}"));
    if name == "lulustream-resolve" {
        tape = tape
            .skip_duplicate_get(2, "https://lulustream.com/d/lufile000001")
            .unwrap_or_else(|e| panic!("{e}"));
    }
    match tape.file.operation.as_str() {
        "check" => {
            assert_eq!(tape.file.environment, "LINK_CHECK");
            replay_check(&tape);
        }
        "resolve" => {
            assert_eq!(tape.file.environment, "DOWNLOAD");
            replay_resolve(&tape);
        }
        "crawl" => {
            assert_eq!(tape.file.environment, "CRAWLER");
            replay_crawl(&tape);
        }
        other => panic!("{name}: unknown operation {other}"),
    }
}

#[test]
fn replays_all_java_recorded_xfs_tapes() {
    let expected: BTreeSet<String> = [
        "katfile-check",
        "katfile-crawl-ajax",
        "katfile-resolve",
        "lulustream-check",
        "lulustream-official-resolve",
        "lulustream-resolve",
        "lulustream-unavailable",
        "uploadrar-captcha",
        "uploadrar-check",
        "uploadrar-password",
        "uploadrar-resolve",
        "uploadrar-wait",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();

    let mut actual = BTreeSet::new();
    for entry in std::fs::read_dir(dir().join("cases")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) == Some("json") {
            let stem = path.file_stem().unwrap().to_str().unwrap().to_owned();
            actual.insert(stem);
        }
    }
    assert_eq!(actual, expected);

    for name in &actual {
        run_case(name);
    }
}

#[test]
fn katfile_tenths_truncates_like_java_and_download2_fills_fields() {
    assert_eq!(
        page::wait_seconds(&KATFILE, "var estimated_time = 25;"),
        Some(2)
    );
    assert_eq!(
        page::wait_seconds(&KATFILE, "var estimated_time = 9;"),
        Some(0)
    );
    let html = r#"<form name="F1" method="POST"><input name="op" value="download2"><input name="adblock_detected" value=""></form>"#;
    let ur = page::download2(&UPLOADRAR, html).unwrap();
    assert!(
        ur.fields
            .iter()
            .any(|(k, v)| k == "adblock_detected" && v == "0")
    );
    assert!(!ur.fields.iter().any(|(k, _)| k == "device_id"));

    let kf = page::download2(&KATFILE, html).unwrap();
    let device = kf
        .fields
        .iter()
        .find(|(k, _)| k == "device_id")
        .map(|(_, v)| v.as_str())
        .unwrap();
    assert_eq!(device.len(), 36);
    assert_eq!(device.as_bytes()[14], b'4');
}
