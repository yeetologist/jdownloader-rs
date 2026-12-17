use http::{HeaderMap, HeaderValue, StatusCode};
use jd_download::expect::{self, Checks, Expected, Kind, Source};
use std::io::Write;

const MD5_ABC: &str = "900150983cd24fb0d6963f7d28e17f72";

fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
    let mut map = HeaderMap::new();
    map.insert("content-length", HeaderValue::from_static("3"));
    for (k, v) in pairs {
        map.append(*k, HeaderValue::from_static(v));
    }
    map
}

fn verdict(found: Option<Expected>) -> Result<(), String> {
    let mut checks = Checks::default();
    checks.add(found);
    let mut tee = checks.tee(Vec::new());
    tee.write_all(b"abc").map_err(|e| e.to_string())?;
    tee.finish().map(|_| ()).map_err(|e| e.to_string())
}

#[test]
fn header_matrix_matches_java_downloader_cases() {
    let full = StatusCode::OK;
    let cases: [(&str, StatusCode, HeaderMap, bool); 12] = [
        (
            "goog-md5-empty",
            full,
            headers(&[("x-goog-hash", "md5=1B2M2Y8AsgTpgAmY7PhCfg==")]),
            false,
        ),
        (
            "goog-md5-correct",
            full,
            headers(&[("x-goog-hash", "md5=kAFQmDzST7DWlj99KOF/cg==")]),
            true,
        ),
        (
            "goog-md5-zero",
            full,
            headers(&[("x-goog-hash", "md5=AAAAAAAAAAAAAAAAAAAAAA==")]),
            true,
        ),
        (
            "goog-crc32c-wrong",
            full,
            headers(&[("x-goog-hash", "crc32c=AAAAAQ==")]),
            false,
        ),
        (
            "goog-md5-wrong-206",
            StatusCode::PARTIAL_CONTENT,
            headers(&[("x-goog-hash", "md5=1B2M2Y8AsgTpgAmY7PhCfg==")]),
            false,
        ),
        (
            "amz-md5-wrong",
            full,
            headers(&[("x-amz-meta-md5-hash", "0123456789abcdef0123456789abcdef")]),
            false,
        ),
        (
            "content-md5-wrong-200",
            full,
            headers(&[("content-md5", "1B2M2Y8AsgTpgAmY7PhCfg==")]),
            false,
        ),
        (
            "content-md5-wrong-206",
            StatusCode::PARTIAL_CONTENT,
            headers(&[("content-md5", "1B2M2Y8AsgTpgAmY7PhCfg==")]),
            true,
        ),
        (
            "goog-crc32c-and-md5",
            full,
            headers(&[(
                "x-goog-hash",
                "crc32c=AAAAAQ==,md5=kAFQmDzST7DWlj99KOF/cg==",
            )]),
            true,
        ),
        (
            "goog-invalid",
            full,
            headers(&[("x-goog-hash", "md5=???")]),
            true,
        ),
        (
            "content-sha1-wrong",
            full,
            headers(&[("content-sha1", "0000000000000000000000000000000000000001")]),
            false,
        ),
        (
            "content-md5-wrong-streaming",
            full,
            headers(&[
                ("content-md5", "1B2M2Y8AsgTpgAmY7PhCfg=="),
                ("x-mod-h264-streaming", "1"),
            ]),
            true,
        ),
    ];
    for (name, status, map, publish) in cases {
        let result = verdict(expect::from_headers(status, &map));
        assert_eq!(result.is_ok(), publish, "{name}: {result:?}");
    }
}

#[test]
fn ordinary_content_md5_needs_a_known_length() {
    let mut map = HeaderMap::new();
    map.insert(
        "content-md5",
        HeaderValue::from_static("1B2M2Y8AsgTpgAmY7PhCfg=="),
    );
    assert_eq!(expect::from_headers(StatusCode::OK, &map), None);
    map.insert("transfer-encoding", HeaderValue::from_static("chunked"));
    assert!(expect::from_headers(StatusCode::OK, &map).is_some());
}

#[test]
fn provider_md5_mismatch_is_reported_by_source() {
    let mut checks = Checks::default();
    checks.add(Expected::provider_md5("0123456789abcdef0123456789abcdef"));
    let mut tee = checks.tee(Vec::new());
    assert!(tee.write_all(b"abc").is_ok());
    let error = tee.finish().err();
    assert_eq!(
        error.as_ref().map(|e| (e.kind, e.source)),
        Some((Kind::Md5, Source::Provider))
    );
    let mut checks = Checks::default();
    checks.add(Expected::provider_md5(MD5_ABC));
    let mut tee = checks.tee(Vec::new());
    assert!(tee.write_all(b"abc").is_ok());
    assert!(tee.finish().is_ok());
}

#[test]
fn untrusted_values_are_ignored_and_pages_detected() {
    assert!(
        !Expected::parse(
            "00000000000000000000000000000000",
            Kind::Md5,
            Source::Header
        )
        .is_some_and(|e| e.is_trusted())
    );
    assert!(Expected::parse("abc", Kind::Md5, Source::Header).is_some());
    assert_eq!(Expected::parse("not hex!", Kind::Md5, Source::Header), None);
    let mut page = HeaderMap::new();
    page.insert(
        "content-type",
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    assert!(expect::looks_like_page(&page));
    page.insert(
        "content-disposition",
        HeaderValue::from_static("attachment; filename=page.html"),
    );
    assert!(!expect::looks_like_page(&page));
    let mut json = HeaderMap::new();
    json.insert("content-type", HeaderValue::from_static("application/json"));
    assert!(expect::looks_like_page(&json));
}
