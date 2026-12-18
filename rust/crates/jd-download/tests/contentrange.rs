use http::{
    HeaderMap, HeaderValue, StatusCode,
    header::{CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, TRANSFER_ENCODING},
};
use jd_download::contentrange::{ContentRange, Decision, Error, ParseError, Request};

#[test]
fn distinguishes_unknown_size_from_empty_and_unsatisfied() -> Result<(), ParseError> {
    let ContentRange::Satisfied(segment) = "\tByTes 007-009/* \t".parse()? else {
        return Err(ParseError::Syntax);
    };
    assert_eq!(segment.offset(), 7);
    assert_eq!(segment.end_inclusive(), 9);
    assert_eq!(segment.length(), 3);
    assert_eq!(segment.total(), None);
    for total in [0, 1, 9, u64::MAX] {
        assert_eq!(
            format!("bytes */{total}").parse(),
            Ok(ContentRange::Unsatisfied { total })
        );
    }
    Ok(())
}

#[test]
fn full_field_grammar_not_a_substring_search() {
    for input in [
        "",
        "bytes",
        "items 0-1/2",
        "byte 0-1/2",
        "bytes\t0-1/2",
        "bytes  0-1/2",
        "bytes */*",
        "bytes /*",
        "bytes */",
        "bytes * /3",
        "bytes 1-/3",
        "bytes -1/3",
        "bytes 0 -1/3",
        "bytes 0- 1/3",
        "bytes 0-1 /3",
        "bytes 0-1/ 3",
        "bytes +0-1/3",
        "bytes 0-+1/3",
        "bytes 0-1/+3",
        "bytes */-1",
        "bytes 0-1/٣",
        "bytes 0-1/{3}",
        "bytes 0-1/3, bytes 1-2/3",
        "bytes 0-1/3\r\n",
        "bytes 0-1/3/4",
        "bytes 0-1/3x",
        " bytes 0-1/3\u{a0}",
        "junk bytes 0-1/3",
        "bytes 0-1/",
        "bytes 0-1",
    ] {
        assert_eq!(
            input.parse::<ContentRange>(),
            Err(ParseError::Syntax),
            "{input:?}"
        );
    }
    let opaque = HeaderValue::from_bytes(b"bytes 0-1/2\xff");
    assert_eq!(
        opaque.as_ref().ok().map(ContentRange::try_from),
        Some(Err(ParseError::Syntax))
    );
}

#[test]
fn rejects_inconsistent_and_unaddressable_ranges() {
    for (input, error) in [
        ("bytes 2-1/*", ParseError::Reversed),
        ("bytes 0-0/0", ParseError::OutsideTotal),
        ("bytes 2-4/4", ParseError::OutsideTotal),
        ("bytes */18446744073709551616", ParseError::Overflow),
        ("bytes 0-1/18446744073709551616", ParseError::Overflow),
        ("bytes 18446744073709551616-1/*", ParseError::Overflow),
        ("bytes 0-18446744073709551616/*", ParseError::Overflow),
        ("bytes 0-18446744073709551615/*", ParseError::Overflow),
        (
            "bytes 18446744073709551615-18446744073709551615/*",
            ParseError::Overflow,
        ),
    ] {
        assert_eq!(input.parse::<ContentRange>(), Err(error), "{input}");
    }
}

#[test]
fn generated_intervals_preserve_exclusive_offsets() -> Result<(), ParseError> {
    for total in [31, 1 << 32, 1 << 63, u64::MAX] {
        for distance in 1..=30 {
            let start = total - distance;
            for end in start..total {
                for first in [0, start] {
                    let value = format!("bytes {first}-{end}/{total}");
                    let ContentRange::Satisfied(segment) = value.parse()? else {
                        return Err(ParseError::Syntax);
                    };
                    assert_eq!(segment.offset(), first);
                    assert_eq!(segment.end_inclusive(), end);
                    assert_eq!(segment.next_offset(), end + 1);
                    assert_eq!(segment.length(), end + 1 - first);
                    assert_eq!(segment.total(), Some(total));
                }
            }
        }
    }
    Ok(())
}

const RESUME: Request = Request {
    start: 4,
    end_inclusive: None,
    expected_total: Some(10),
};
const PARTIAL: StatusCode = StatusCode::PARTIAL_CONTENT;
const UNSAT: StatusCode = StatusCode::RANGE_NOT_SATISFIABLE;

fn headers(range: &'static str) -> HeaderMap {
    let mut fields = HeaderMap::new();
    fields.insert(CONTENT_RANGE, HeaderValue::from_static(range));
    fields
}

#[test]
fn ignored_range_restarts_without_reusing_old_size() -> Result<(), Error> {
    let mut fields = HeaderMap::new();
    assert_eq!(
        RESUME.decide(StatusCode::OK, &fields)?,
        Decision::Restart { length: None }
    );
    fields.insert(CONTENT_LENGTH, HeaderValue::from_static("0"));
    assert_eq!(
        RESUME.decide(StatusCode::OK, &fields)?,
        Decision::Restart { length: Some(0) }
    );
    assert_eq!(
        RESUME.decide(StatusCode::OK, &headers("bytes 4-9/10")),
        Err(Error::UnexpectedRange)
    );
    for status in [
        StatusCode::NO_CONTENT,
        StatusCode::NOT_MODIFIED,
        StatusCode::BAD_GATEWAY,
    ] {
        assert_eq!(
            RESUME.decide(status, &headers("bytes 4-9/10")),
            Err(Error::Status(status))
        );
    }
    Ok(())
}

#[test]
fn unsatisfied_is_never_proof_of_completion() -> Result<(), Error> {
    let req = Request {
        expected_total: None,
        ..RESUME
    };
    let mut fields = headers("bytes */4");
    fields.insert(CONTENT_LENGTH, HeaderValue::from_static("52"));
    assert_eq!(
        req.decide(UNSAT, &fields)?,
        Decision::VerifyExisting { total: 4 }
    );
    assert_eq!(
        req.decide(UNSAT, &headers("bytes */0"))?,
        Decision::PastEnd { total: 0 }
    );
    assert_eq!(
        req.decide(UNSAT, &headers("bytes */5")),
        Err(Error::StillSatisfiable)
    );
    assert_eq!(
        RESUME.decide(UNSAT, &fields),
        Err(Error::TotalMismatch {
            expected: 10,
            reported: Some(4)
        })
    );
    assert_eq!(
        req.decide(UNSAT, &headers("bytes */*")),
        Err(Error::Range(ParseError::Syntax))
    );
    assert_eq!(
        req.decide(UNSAT, &headers("bytes 0-3/4")),
        Err(Error::UnexpectedRange)
    );
    assert_eq!(req.decide(PARTIAL, &fields), Err(Error::UnexpectedRange));
    for status in [PARTIAL, UNSAT] {
        assert_eq!(
            req.decide(status, &HeaderMap::new()),
            Err(Error::MissingRange)
        );
    }
    Ok(())
}

#[test]
fn requires_exact_interval_and_evidence_for_expected_total() -> Result<(), Error> {
    let req = Request {
        end_inclusive: Some(7),
        ..RESUME
    };
    for (input, error) in [
        (
            "bytes 3-7/10",
            Error::StartMismatch {
                expected: 4,
                reported: 3,
            },
        ),
        (
            "bytes 5-7/10",
            Error::StartMismatch {
                expected: 4,
                reported: 5,
            },
        ),
        (
            "bytes 4-6/10",
            Error::EndMismatch {
                expected: 7,
                reported: 6,
            },
        ),
        (
            "bytes 4-8/10",
            Error::EndMismatch {
                expected: 7,
                reported: 8,
            },
        ),
        (
            "bytes 4-7/11",
            Error::TotalMismatch {
                expected: 10,
                reported: Some(11),
            },
        ),
        (
            "bytes 4-7/*",
            Error::TotalMismatch {
                expected: 10,
                reported: None,
            },
        ),
    ] {
        assert_eq!(req.decide(PARTIAL, &headers(input)), Err(error));
    }
    assert_eq!(
        RESUME.decide(PARTIAL, &headers("bytes 4-7/10")),
        Err(Error::EndMismatch {
            expected: 9,
            reported: 7
        })
    );
    let reversed = Request {
        end_inclusive: Some(3),
        ..RESUME
    };
    assert_eq!(
        reversed.decide(StatusCode::OK, &HeaderMap::new()),
        Err(Error::ReversedRequest)
    );
    for end_inclusive in [None, Some(7)] {
        let unknown = Request {
            end_inclusive,
            expected_total: None,
            ..req
        };
        let Decision::Append(segment) = unknown.decide(PARTIAL, &headers("bytes 4-7/*"))? else {
            return Err(Error::UnexpectedRange);
        };
        assert_eq!(segment.total(), None);
        assert_eq!(segment.check_delivered(4)?, 8);
    }
    Ok(())
}

#[test]
fn rejects_ambiguous_or_unsafe_headers() -> Result<(), Error> {
    for (name, value) in [
        (CONTENT_RANGE, "bytes 4-9/10"),
        (CONTENT_LENGTH, "6"),
        (CONTENT_TYPE, "text/plain"),
        (CONTENT_ENCODING, "identity"),
        (TRANSFER_ENCODING, "chunked"),
    ] {
        let mut fields = headers("bytes 4-9/10");
        fields.insert(&name, HeaderValue::from_static(value));
        fields.append(&name, HeaderValue::from_static(value));
        assert_eq!(RESUME.decide(PARTIAL, &fields), Err(Error::Repeated(name)));
    }
    for (name, value) in [
        (CONTENT_LENGTH, "5"),
        (CONTENT_LENGTH, "7"),
        (CONTENT_LENGTH, "6, 6"),
        (CONTENT_LENGTH, "+6"),
        (CONTENT_LENGTH, "18446744073709551616"),
        (CONTENT_LENGTH, ""),
        (CONTENT_TYPE, "MuLtiPART/ByteRanges; boundary=foo"),
        (CONTENT_TYPE, "multipart/mixed"),
        (CONTENT_TYPE, "text/plain, multipart/byteranges"),
        (CONTENT_TYPE, "bad"),
        (CONTENT_ENCODING, "gzip"),
        (CONTENT_ENCODING, "identity, identity"),
        (CONTENT_ENCODING, ""),
        (TRANSFER_ENCODING, "gzip, chunked"),
        (TRANSFER_ENCODING, "deflate"),
        (CONTENT_RANGE, "bytes 4-9/10, bytes 4-9/10"),
    ] {
        let mut fields = headers("bytes 4-9/10");
        fields.insert(&name, HeaderValue::from_static(value));
        assert!(RESUME.decide(PARTIAL, &fields).is_err(), "{name}: {value}");
    }
    let mut fields = headers("bytes 4-9/10");
    fields.insert(CONTENT_ENCODING, HeaderValue::from_static(" Identity\t"));
    fields.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream; charset=UTF-8"),
    );
    fields.insert(TRANSFER_ENCODING, HeaderValue::from_static("Chunked"));
    assert!(matches!(
        RESUME.decide(PARTIAL, &fields)?,
        Decision::Append(_)
    ));
    fields.insert(CONTENT_LENGTH, HeaderValue::from_static("6"));
    assert_eq!(RESUME.decide(PARTIAL, &fields), Err(Error::AmbiguousLength));
    Ok(())
}

#[test]
fn generated_responses_clip_only_at_eof_and_check_delivery()
-> Result<(), Box<dyn std::error::Error>> {
    for total in [1_u64, 19, 1 << 32, u64::MAX] {
        for start in total.saturating_sub(19)..total {
            for end_inclusive in [
                None,
                Some(start),
                Some(total - 1),
                Some(total),
                Some(u64::MAX),
            ] {
                let req = Request {
                    start,
                    end_inclusive,
                    expected_total: Some(total),
                };
                let end = end_inclusive.map_or(total - 1, |n| n.min(total - 1));
                let len = end - start + 1;
                let mut fields = HeaderMap::new();
                fields.insert(
                    CONTENT_RANGE,
                    format!("bytes {start}-{end}/{total}").parse()?,
                );
                fields.insert(CONTENT_LENGTH, HeaderValue::from(len));
                let Decision::Append(segment) = req.decide(PARTIAL, &fields)? else {
                    return Err("not appendable".into());
                };
                assert_eq!(segment.offset(), start);
                assert_eq!(segment.total(), Some(total));
                for actual in [len - 1, len + 1, u64::MAX] {
                    assert_eq!(
                        segment.check_delivered(actual),
                        Err(Error::DeliveryMismatch {
                            expected: len,
                            actual
                        })
                    );
                }
                assert_eq!(segment.check_delivered(len)?, end + 1);
            }
        }
    }
    Ok(())
}

#[test]
fn truncated_body_retries_from_last_verified_offset() -> Result<(), Box<dyn std::error::Error>> {
    use jd_form::fixedreader::FixedReader;
    use std::io::{self, ErrorKind};

    let mut fields = headers("bytes 4-9/10");
    fields.insert(CONTENT_LENGTH, HeaderValue::from_static("06"));
    let mut existing = b"0123".to_vec();
    let body = b"456789";
    for cut in 0..=body.len() {
        let Decision::Append(segment) = RESUME.decide(PARTIAL, &fields)? else {
            return Err("expected partial response".into());
        };
        assert_eq!(segment.offset(), u64::try_from(existing.len())?);
        let mut reader = FixedReader::new(&body[..cut], segment.length());
        let mut staged = Vec::new();
        match io::copy(&mut reader, &mut staged) {
            Err(error) => {
                assert_eq!(error.kind(), ErrorKind::UnexpectedEof);
                assert!(
                    segment
                        .check_delivered(u64::try_from(staged.len())?)
                        .is_err()
                );
            }
            Ok(count) => {
                assert_eq!(segment.check_delivered(count)?, 10);
                existing.extend(staged);
            }
        }
    }
    assert_eq!(existing, b"0123456789");
    Ok(())
}

#[test]
fn rejects_hidden_lists_and_malformed_media_parameters() -> Result<(), Error> {
    let mut fields = headers("bytes 4-9/10");
    for value in [
        "text/plain; a=b, multipart/byteranges",
        "text/plain; a=\"b\", multipart/byteranges",
        "text/plain; a=\"unterminated",
        "text/plain; a=",
        "text/plain; =b",
        "text/plain; a",
        "text/plain; a=\"missing escape\\",
        "text/plain; a=\"b\"junk",
        "multipart /byteranges",
    ] {
        fields.insert(CONTENT_TYPE, HeaderValue::from_static(value));
        assert_eq!(
            RESUME.decide(PARTIAL, &fields),
            Err(Error::Malformed(CONTENT_TYPE)),
            "{value}"
        );
    }
    fields.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/plain; note=\"a; b, \\\"c\"; charset=utf-8"),
    );
    assert!(matches!(
        RESUME.decide(PARTIAL, &fields)?,
        Decision::Append(_)
    ));
    Ok(())
}

#[test]
fn rejects_conflicts_before_recovery_decisions() {
    for status in [StatusCode::OK, PARTIAL, UNSAT] {
        let mut fields = HeaderMap::new();
        fields.append(CONTENT_LENGTH, HeaderValue::from_static("6"));
        fields.append(CONTENT_LENGTH, HeaderValue::from_static("9"));
        assert_eq!(
            RESUME.decide(status, &fields),
            Err(Error::Repeated(CONTENT_LENGTH))
        );
        fields.clear();
        fields.append(CONTENT_RANGE, HeaderValue::from_static("bytes 4-9/10"));
        fields.append(CONTENT_RANGE, HeaderValue::from_static("bytes */4"));
        assert_eq!(
            RESUME.decide(status, &fields),
            Err(Error::Repeated(CONTENT_RANGE))
        );
    }
}
