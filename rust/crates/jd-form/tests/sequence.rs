use jd_form::{
    limits::Limits,
    redirect::Method,
    response::Response,
    sequence::{Error, replay},
    streaming,
};
use std::io::{BufRead, BufReader, Read};

fn fixed_or_empty<R: BufRead>(
    reader: &mut R,
    method: Method,
) -> Result<(i32, Response), streaming::Error> {
    let limits = Limits {
        head: 1024,
        encoded: 4096,
        decoded: 4096,
        ratio: 100,
    };
    let response = streaming::replay(reader, method, limits)?;
    Ok((response.status, response))
}

fn bytes(hex: &str) -> Result<Vec<u8>, std::num::ParseIntError> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
        .collect()
}

#[test]
fn fragmented_fixed_java_responses_share_one_reader() {
    let mut wire = Vec::new();
    let mut bodies = Vec::new();
    for line in include_str!("../../../fixtures/streaming.jsonl").lines() {
        let row: serde_json::Value = serde_json::from_str(line).unwrap();
        let message = bytes(row["wire"].as_str().unwrap()).unwrap();
        let mut head = message
            .split(|b| *b == b'\n')
            .take_while(|line| *line != b"\r");
        if head.any(|line| line.starts_with(b"Content-Length:")) {
            wire.extend(message);
            bodies.push(bytes(row["body"].as_str().unwrap()).unwrap());
        }
    }
    assert_eq!(bodies.len(), 12);
    wire.extend(b"suffix");
    for width in [1, 7, 4096] {
        let mut reader = BufReader::with_capacity(width, wire.as_slice());
        let mut responses = replay(&mut reader, [Method::Get; 12], 0, fixed_or_empty);
        for expected in &bodies {
            let response = responses.next().unwrap().unwrap();
            assert_eq!(response.status, 200);
            assert_eq!(&response.body, expected);
        }
        assert!(responses.next().is_none());
        drop(responses);
        let mut suffix = Vec::new();
        reader.read_to_end(&mut suffix).unwrap();
        assert_eq!(suffix, b"suffix");
    }
}

#[test]
fn informational_budget_resets_for_each_method() {
    use Method::{Get, Head, Post};
    let mut wire = b"HTTP/1.1 103 Early Hints\r\n\r\n\
        HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n\
        HTTP/1.1 100 Continue\r\n\r\n\
        HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc\
        HTTP/1.1 204 No Content\r\n\r\n\
        HTTP/1.1 304 Not Modified\r\n\r\nnext"
        .as_slice();
    let methods = [Method::Head, Method::Post, Method::Get, Method::Get];
    let mut seen = Vec::new();
    let mut responses = replay(&mut wire, methods, 1, |reader, method| {
        seen.push(method);
        fixed_or_empty(reader, method)
    });
    for (status, body) in [(200, ""), (200, "abc"), (204, ""), (304, "")] {
        let response = responses.next().unwrap().unwrap();
        assert_eq!(response.status, status);
        assert_eq!(response.body, body.as_bytes());
    }
    drop(responses);
    assert_eq!(seen, [Head, Head, Post, Post, Get, Get]);
    assert_eq!(wire, b"next");
}

#[test]
fn excess_informational_and_upgrade_stop_before_suffix() {
    for (heads, upgrade) in [
        (
            "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 103 Early Hints\r\n\r\n",
            false,
        ),
        ("HTTP/1.1 101 Switching Protocols\r\n\r\n", true),
    ] {
        let suffix = "HTTP/1.1 204 No Content\r\n\r\n";
        let input = format!("{heads}{suffix}");
        let mut wire = input.as_bytes();
        let mut responses = replay(&mut wire, [Method::Get; 2], 1, fixed_or_empty);
        let error = responses.next().unwrap().unwrap_err();
        if upgrade {
            assert!(matches!(error, Error::Upgrade));
        } else {
            assert!(matches!(error, Error::InformationalLimit));
        }
        assert!(responses.next().is_none());
        drop(responses);
        assert_eq!(wire, suffix.as_bytes());
    }
}

#[test]
fn injected_decoder_failure_is_terminal() {
    let mut wire = b"abrest".as_slice();
    let mut responses = replay(&mut wire, [Method::Get; 3], 0, |reader, _| {
        let mut byte = [0];
        reader.read_exact(&mut byte).unwrap();
        if byte == *b"a" {
            Ok((200, 42))
        } else {
            Err(byte)
        }
    });
    assert_eq!(responses.next().unwrap().unwrap(), 42);
    assert!(matches!(responses.next(), Some(Err(Error::Decode([b'b'])))));
    assert!(responses.next().is_none());
    drop(responses);
    assert_eq!(wire, b"rest");
}

#[test]
fn zero_budget_and_invalid_status_fail_after_one_decode() {
    for (status, expected) in [
        (100, Error::InformationalLimit),
        (99, Error::InvalidStatus(99)),
        (600, Error::InvalidStatus(600)),
    ] {
        let mut wire = b"ab".as_slice();
        let mut responses = replay(&mut wire, [Method::Get; 2], 0, |reader, _| {
            reader.consume(1);
            Ok::<_, ()>((status, ()))
        });
        assert_eq!(responses.next(), Some(Err(expected)));
        assert_eq!(responses.next(), None);
        drop(responses);
        assert_eq!(wire, b"b");
    }
}
