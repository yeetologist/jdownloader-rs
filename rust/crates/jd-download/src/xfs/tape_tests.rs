use super::{crawl::crawl, file::check_with, *};
use crate::{
    hostweb::{Api, tape::Tape},
    probe::Response,
};
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use serde_json::Value;
use std::{
    collections::{BTreeSet, VecDeque},
    io::{self, Cursor, Read},
    path::PathBuf,
    sync::Mutex,
};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/xfs")
}

fn expected_chunks(chunks: i64) -> usize {
    match chunks {
        0 => crate::providers::DIRECT_MAX_CHUNKS,
        1 => 1,
        c if c < 0 => usize::try_from(-c).unwrap(),
        c => usize::try_from(c).unwrap(),
    }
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

fn replay_resolve(case_name: &str, tape: &Tape) {
    let input = Url::parse(&tape.file.input).unwrap();
    let out = &tape.file.outcome;
    match out["kind"].as_str().unwrap() {
        "resolved" => {
            let file = File::open(tape, &input, &CancelToken::default())
                .unwrap_or_else(|e| panic!("open failed: {e}"));
            assert_eq!(
                file.current.lock().unwrap().media.as_str(),
                out["url"].as_str().unwrap()
            );
            assert_eq!(file.name(), out["filename"].as_str());
            assert_eq!(file.resumable(), out["resume"].as_bool().unwrap());
            let chunks = out["chunks"].as_i64().unwrap();
            assert_eq!(file.max_chunks(usize::MAX), expected_chunks(chunks));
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
            assert_error_outcome(case_name, err, out);
        }
        other => panic!("unexpected resolve outcome kind {other}"),
    }
}

fn assert_error_outcome(case_name: &str, err: Error, out: &Value) {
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
        "unsupported" => assert_eq!(err, Error::Unsupported),
        "plugin_defect" if case_name == "lulustream-unavailable" => {
            assert_eq!(out["java_status"].as_i64(), Some(4_194_304));
            assert_eq!(err, Error::Unsupported);
        }
        other => panic!("{case_name}: unhandled error category {other}: got {err:?}"),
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

fn run_tape(name: &str, tape: &Tape) {
    match tape.file.operation.as_str() {
        "check" => {
            assert_eq!(tape.file.environment, "LINK_CHECK");
            replay_check(tape);
        }
        "resolve" => {
            assert_eq!(tape.file.environment, "DOWNLOAD");
            replay_resolve(name, tape);
        }
        "crawl" => {
            assert_eq!(tape.file.environment, "CRAWLER");
            replay_crawl(tape);
        }
        other => panic!("{name}: unknown operation {other}"),
    }
}

#[test]
fn replays_strict_java_recorded_xfs_tapes() {
    let strict: BTreeSet<String> = [
        "katfile-check",
        "katfile-crawl-ajax",
        "katfile-resolve",
        "lulustream-check",
        "lulustream-official-resolve",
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
    let documented: BTreeSet<String> = ["lulustream-resolve"]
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
    let expected: BTreeSet<String> = strict.union(&documented).cloned().collect();
    assert_eq!(actual, expected);

    for name in &strict {
        let tape = Tape::load(dir(), name).unwrap_or_else(|e| panic!("{e}"));
        run_tape(name, &tape);
    }
}

#[test]
fn replays_lulustream_resolve_documented_divergence() {
    let tape = Tape::load(dir(), "lulustream-resolve")
        .unwrap_or_else(|e| panic!("{e}"))
        .skip_identical_duplicate_get(2, "https://lulustream.com/d/lufile000001")
        .unwrap_or_else(|e| panic!("{e}"));
    run_tape("lulustream-resolve", &tape);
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

struct SeqReq {
    url: String,
    referer: Option<String>,
    cookie: Option<String>,
}

struct SeqApi {
    seen: Mutex<Vec<SeqReq>>,
    replies: Mutex<VecDeque<Response>>,
}

impl SeqApi {
    fn new(replies: Vec<Response>) -> Self {
        Self {
            seen: Mutex::new(Vec::new()),
            replies: Mutex::new(replies.into()),
        }
    }
}

impl Api for SeqApi {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        let referer = headers
            .get(header::REFERER)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        self.seen.lock().unwrap().push(SeqReq {
            url: url.as_str().to_owned(),
            referer,
            cookie: cookie.and_then(|v| v.to_str().ok().map(str::to_owned)),
        });
        self.replies
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| io::Error::other("no reply"))
    }

    fn post(
        &self,
        url: &Url,
        headers: &HeaderMap,
        _body: String,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        let referer = headers
            .get(header::REFERER)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        self.seen.lock().unwrap().push(SeqReq {
            url: url.as_str().to_owned(),
            referer,
            cookie: cookie.and_then(|v| v.to_str().ok().map(str::to_owned)),
        });
        self.replies
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| io::Error::other("no reply"))
    }
}

fn resp(status: u16, body: &[u8], headers: &[(&str, &str)]) -> Response {
    let mut b = http::Response::builder().status(status);
    for (k, v) in headers {
        b = b.header(*k, *v);
    }
    let reader: Box<dyn Read + Send> = Box::new(Cursor::new(body.to_vec()));
    b.body(reader).unwrap()
}

#[test]
fn renewal_persists_rotated_cookies_and_referer_and_media_redirects_absorb_cookies() {
    let landing_v1 = r#"<html><input name="fname" value="demo.rar"><a href="https://s1.uploadrar.com/d/oldtok/demo.rar">direct</a></html>"#;
    let landing_v2 = r#"<html><input name="fname" value="demo.rar"><a href="https://s1.uploadrar.com/d/newtok/demo.rar">direct</a></html>"#;
    let api = SeqApi::new(vec![
        resp(
            200,
            landing_v1.as_bytes(),
            &[
                ("content-type", "text/html"),
                ("set-cookie", "xfss=tok1; Domain=uploadrar.com; Path=/"),
            ],
        ),
        resp(403, b"expired", &[("content-type", "text/plain")]),
        resp(
            302,
            b"",
            &[("location", "https://uploadrar.com/urfile000001?v=2")],
        ),
        resp(
            200,
            landing_v2.as_bytes(),
            &[
                ("content-type", "text/html"),
                ("set-cookie", "xfss=tok2; Domain=uploadrar.com; Path=/"),
            ],
        ),
        resp(
            302,
            b"",
            &[
                ("location", "https://s2.uploadrar.com/d/final/demo.rar"),
                ("set-cookie", "cdn=hop1; Domain=uploadrar.com; Path=/"),
            ],
        ),
        resp(
            200,
            b"DATA1",
            &[("content-type", "application/octet-stream")],
        ),
        resp(
            200,
            b"DATA2",
            &[("content-type", "application/octet-stream")],
        ),
    ]);
    let input = Url::parse("https://uploadrar.com/urfile000001").unwrap();
    let file = File::open(&api, &input, &CancelToken::default()).unwrap();
    let cloned = file.clone();

    let mut r1 = file.fetch(&api, &HeaderMap::new()).unwrap();
    let mut b1 = Vec::new();
    r1.body_mut().read_to_end(&mut b1).unwrap();
    assert_eq!(b1, b"DATA1");

    let mut r2 = cloned.fetch(&api, &HeaderMap::new()).unwrap();
    let mut b2 = Vec::new();
    r2.body_mut().read_to_end(&mut b2).unwrap();
    assert_eq!(b2, b"DATA2");

    let seen = api.seen.lock().unwrap();
    let redirect_hop = &seen[5];
    assert_eq!(
        redirect_hop.url,
        "https://s2.uploadrar.com/d/final/demo.rar"
    );
    assert_eq!(
        redirect_hop.referer.as_deref(),
        Some("https://uploadrar.com/urfile000001?v=2")
    );
    assert!(
        redirect_hop
            .cookie
            .as_deref()
            .unwrap()
            .contains("xfss=tok2")
    );
    assert!(redirect_hop.cookie.as_deref().unwrap().contains("cdn=hop1"));

    let second_fetch = &seen[6];
    assert_eq!(
        second_fetch.url,
        "https://s1.uploadrar.com/d/newtok/demo.rar"
    );
    assert_eq!(
        second_fetch.referer.as_deref(),
        Some("https://uploadrar.com/urfile000001?v=2")
    );
    assert!(
        second_fetch
            .cookie
            .as_deref()
            .unwrap()
            .contains("xfss=tok2")
    );
    assert!(second_fetch.cookie.as_deref().unwrap().contains("cdn=hop1"));
}
