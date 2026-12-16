use jd_form::{
    limits::Limits,
    redirect::Method,
    streaming::{Error, replay},
};
use std::io::BufReader;

const LIMITS: Limits = Limits {
    head: 1024,
    encoded: 4096,
    decoded: 4096,
    ratio: 100,
};
fn bytes(hex: &str) -> Result<Vec<u8>, std::num::ParseIntError> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
        .collect()
}

#[test]
fn fragmented_java_messages() {
    let fixed = include_str!("../../../fixtures/streaming.jsonl");
    assert_eq!(fixed.lines().count(), 36);
    let fresh = std::env::var_os("JD_STREAMING_CASES")
        .map(std::fs::read_to_string)
        .transpose()
        .unwrap()
        .unwrap_or_default();
    for line in fixed.lines().chain(fresh.lines()) {
        let row: serde_json::Value = serde_json::from_str(line).unwrap();
        let wire = bytes(row["wire"].as_str().unwrap()).unwrap();
        let expected = bytes(row["body"].as_str().unwrap()).unwrap();
        for width in [1, 7, 1024] {
            let mut reader = BufReader::with_capacity(width, wire.as_slice());
            let result = replay(&mut reader, Method::Get, LIMITS).unwrap();
            assert_eq!(result.status, 200);
            assert_eq!(result.body, expected, "{line}");
        }
    }
}

#[test]
fn no_body_or_exact_length_preserves_suffix() {
    for (method, status, n) in [
        (Method::Head, 200, 0),
        (Method::Get, 204, 0),
        (Method::Get, 304, 0),
        (Method::Get, 200, 3),
    ] {
        let input = format!("HTTP/1.1 {status} X\r\nContent-Length: 3\r\n\r\nabcnext");
        let mut wire = input.as_bytes();
        let result = replay(&mut wire, method, LIMITS).unwrap();
        assert_eq!(result.body, &b"abc"[..n]);
        assert_eq!(wire, &b"abcnext"[n..]);
    }
}

#[test]
fn rejects_invalid_framing_and_unknown_encodings() {
    for field in [
        "Content-Length: 4",
        "Content-Length: -1",
        "Content-Length: 1\r\nContent-Length: 3",
        "Transfer-Encoding: chunked\r\nContent-Length: 3",
        "Transfer-Encoding: chunked",
        "Transfer-Encoding: other",
        "Content-Encoding: unknown",
        "Content-Encoding: gzip, br",
    ] {
        let wire = format!("HTTP/1.1 200 OK\r\n{field}\r\n\r\nabc");
        assert!(
            replay(&mut wire.as_bytes(), Method::Get, LIMITS).is_err(),
            "{field}"
        );
    }
}

#[test]
fn brotli_and_limits() {
    let wire = b"HTTP/1.1 200 OK\r\nContent-Encoding: br\r\n\r\n\x21\x10\x00\x04hello\x03";
    assert_eq!(
        replay(&mut wire.as_slice(), Method::Get, LIMITS)
            .unwrap()
            .body,
        b"hello"
    );
    let small = Limits {
        decoded: 4,
        ..LIMITS
    };
    assert!(matches!(
        replay(&mut wire.as_slice(), Method::Get, small),
        Err(Error::Brotli(_))
    ));
    let tight = Limits {
        encoded: 5,
        ..LIMITS
    };
    assert!(matches!(
        replay(&mut wire.as_slice(), Method::Get, tight),
        Err(Error::Limit(_))
    ));
    let tight = Limits { ratio: 0, ..LIMITS };
    assert!(matches!(
        replay(&mut wire.as_slice(), Method::Get, tight),
        Err(Error::Brotli(_))
    ));
}
