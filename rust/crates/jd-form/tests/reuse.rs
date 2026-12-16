use jd_form::bodymode::{Mode, mode};
use jd_form::redirect::Method;
use jd_form::responseheaders::ResponseHeaders;
use jd_form::reuse::{Completion, Version, eligible};
use serde_json::Value;

fn check(version: Version, fields: &str) -> bool {
    eligible(
        version,
        Method::Get,
        200,
        Mode::Fixed(3),
        Completion::Complete,
        &ResponseHeaders::parse(&format!("Content-Length: 3\r\n{fields}")),
        false,
    )
}

#[test]
fn persistence_requires_agreement_across_all_fields() {
    assert!(check(Version::Http11, ""));
    assert!(!check(Version::Http10, ""));
    for version in [Version::Http10, Version::Http11] {
        assert!(check(version, "Connection: kEep-Alive"));
        assert!(check(
            version,
            "Connection: keep-alive,\tKEEP-ALIVE\r\nconnection: keep-alive"
        ));
        for fields in [
            "Connection: close",
            "Connection: Keep-Alive\r\ncONNECTION: CLoSE",
            "Connection: close, Keep-Alive",
            "Connection: keep-alive, Upgrade",
            "Connection: keep-alive,",
            "Connection: keep-alive, x-extension",
            "Connection: keep-alive\r\nUpgrade: example",
            "Connection: keep-alive\r\nProxy-Connection: close",
            "Connection: keep-alive\r\nmalformed",
            "Connection: keep-alive\r\nOther: text\rConnection: close",
        ] {
            assert!(!check(version, fields), "{fields}");
        }
    }
}

#[test]
fn requires_clean_completion_and_open_request() {
    let headers = ResponseHeaders::parse("Transfer-Encoding: Chunked\r\nConnection: keep-alive");
    let reuse = |version, completion, close| {
        eligible(
            version,
            Method::Post,
            200,
            Mode::Chunked,
            completion,
            &headers,
            close,
        )
    };
    assert!(reuse(Version::Http11, Completion::Complete, false));
    assert!(!reuse(Version::Http10, Completion::Complete, false));
    assert!(!reuse(Version::Http11, Completion::Complete, true));
    assert!(!reuse(Version::Http11, Completion::Incomplete, false));
    assert!(!reuse(Version::Http11, Completion::Error, false));
}

fn complete(method: Method, status: i32, framing: Mode, fields: &str) -> bool {
    eligible(
        Version::Http11,
        method,
        status,
        framing,
        Completion::Complete,
        &ResponseHeaders::parse(fields),
        false,
    )
}

#[test]
fn no_body_and_final_status_rules() {
    let length = "Content-Length: 3";
    assert!(complete(Method::Head, 200, Mode::Empty, length));
    assert!(complete(Method::Get, 304, Mode::Empty, length));
    assert!(complete(Method::Get, 204, Mode::Empty, ""));
    assert!(!complete(Method::Get, 204, Mode::Empty, length));
    assert!(!complete(Method::Head, 200, Mode::Fixed(3), length));
    for status in [0, 100, 101, 103, 204, 205, 304, 600, 999] {
        assert!(!complete(Method::Get, status, Mode::Fixed(3), length));
    }
    assert!(!complete(Method::Head, 101, Mode::Empty, ""));
}

#[test]
fn rejects_ambiguous_or_unconfirmed_framing() {
    for fields in [
        "Content-Length: 3",
        "Content-Length: 4",
        "Transfer-Encoding: chunked",
        "Transfer-Encoding: gzip",
    ] {
        assert!(!check(Version::Http11, fields));
    }
    for framing in [Mode::Empty, Mode::Fixed(3), Mode::Chunked, Mode::UntilEof] {
        assert!(!complete(Method::Get, 200, framing, ""));
        assert!(!complete(Method::Get, 200, framing, "Content-Length: 4"));
    }
    for fields in [
        "Content-Length: +3",
        "Content-Length: 3, 3",
        "Transfer-Encoding: chunked\nTransfer-Encoding: chunked",
        "Transfer-Encoding: chunked\nContent-Length: 3",
    ] {
        assert!(!complete(Method::Head, 200, Mode::Empty, fields));
    }
}

#[test]
fn recorded_fixed_bodies_require_full_declared_length() -> Result<(), Box<dyn std::error::Error>> {
    let mut count = 0;
    for line in include_str!("../../../fixtures/bodymode.jsonl").lines() {
        let row: Value = serde_json::from_str(line)?;
        let case = &row[0];
        if case[0] != "GET" || case[1] != 200 || case[3] != false || !row[2].is_null() {
            continue;
        }
        let raw = case[2].as_str().ok_or("length")?.trim();
        if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let length = raw.parse::<u64>()?;
        let full = u64::try_from(row[1].as_str().ok_or("output")?.len() / 2)? == length;
        let completion = if full {
            Completion::Complete
        } else {
            Completion::Incomplete
        };
        let headers = ResponseHeaders::parse(&format!("Content-Length: {raw}"));
        assert_eq!(
            eligible(
                Version::Http11,
                Method::Get,
                200,
                mode(Method::Get, 200, Some(length), false),
                completion,
                &headers,
                false
            ),
            full,
            "{line}"
        );
        count += 1;
    }
    assert_eq!(count, 7);
    Ok(())
}
