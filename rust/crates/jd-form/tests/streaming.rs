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
            let mut reader = BufReader::with_capacity(width, wire.as_slice());
            let mut body = Vec::new();
            let receipt =
                jd_form::incremental::replay(&mut reader, &mut body, Method::Get, LIMITS).unwrap();
            assert_eq!(receipt.head.status, 200);
            assert_eq!(receipt.written, expected.len() as u64);
            assert_eq!(body, expected, "{line}");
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
#[test]
fn incremental_sequence_preserves_trailers_and_suffix() {
    use jd_form::{
        incremental,
        responseheaders::ResponseHeaders,
        reuse::{self, Completion, Version},
        sequence,
    };
    let wire=b"HTTP/1.1 103 Early Hints\r\n\r\nHTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Encoding: br\r\n\r\nA\r\n\x21\x10\x00\x04hello\x03\r\n0\r\nX-Check: done\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\n!suffix";
    for width in [1, 7, 4096] {
        let mut reader = BufReader::with_capacity(width, wire.as_slice());
        let mut output = Vec::new();
        let receipts = sequence::replay(&mut reader, [Method::Get; 2], 1, |reader, method| {
            incremental::replay(reader, &mut output, method, LIMITS)
                .map(|receipt| (receipt.head.status, receipt))
        })
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
        assert_eq!(output, b"hello!");
        assert_eq!(receipts[0].trailers.get("X-Check"), Some("done"));
        assert_eq!((receipts[0].encoded, receipts[0].written), (10, 5));
        for receipt in receipts {
            assert!(reuse::eligible(
                Version::Http11,
                Method::Get,
                receipt.head.status,
                receipt.mode,
                Completion::Complete,
                &ResponseHeaders::parse(&receipt.head.header_block),
                false
            ));
        }
        let mut suffix = Vec::new();
        std::io::Read::read_to_end(&mut reader, &mut suffix).unwrap();
        assert_eq!(suffix, b"suffix");
    }
}

#[test]
fn incomplete_transfers_do_not_return_receipts() {
    use jd_form::{
        cancel::{CancelToken, Cancellable},
        incremental,
    };
    for wire in [
        "Content-Length: 5\r\n\r\nabc",
        "Transfer-Encoding: chunked\r\n\r\n1\r\nx\r\n0\r\n",
        "Content-Encoding: unknown\r\n\r\nabc",
        "Content-Length: 3\r\nTransfer-Encoding: chunked\r\n\r\nabc",
    ] {
        let message = format!("HTTP/1.1 200 OK\r\n{wire}");
        assert!(
            incremental::replay(
                &mut message.as_bytes(),
                &mut Vec::new(),
                Method::Get,
                LIMITS
            )
            .is_err()
        );
    }
    let wire = b"HTTP/1.1 200 OK\r\n\r\nabc";
    let token = CancelToken::default();
    let mut reader = Cancellable::new(wire.as_slice(), token.clone());
    token.cancel();
    assert!(incremental::replay(&mut reader, &mut Vec::new(), Method::Get, LIMITS).is_err());
    for limits in [
        Limits {
            encoded: 2,
            ..LIMITS
        },
        Limits {
            decoded: 2,
            ..LIMITS
        },
        Limits { ratio: 0, ..LIMITS },
    ] {
        let mut body = Vec::new();
        assert!(incremental::replay(&mut wire.as_slice(), &mut body, Method::Get, limits).is_err());
        assert!(body.len() <= limits.output_limit(limits.encoded).min(limits.encoded));
    }
}

#[test]
fn unknown_length_ratio_checked_before_completion() {
    let wire = b"HTTP/1.1 200 OK\r\nContent-Encoding: deflate\r\n\r\n\x4b\x4c\x44\x05\x00";
    let mut body = Vec::new();
    let result = jd_form::incremental::replay(
        &mut wire.as_slice(),
        &mut body,
        Method::Get,
        Limits { ratio: 1, ..LIMITS },
    );
    assert!(matches!(
        result,
        Err(jd_form::incremental::Error::Replay(Error::Limit(
            jd_form::limits::Error::Ratio { .. }
        )))
    ));
}
