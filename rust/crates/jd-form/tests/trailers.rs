use jd_form::trailers::{Error, read};
use serde_json::Value;
use std::io::{BufReader, Read};

type Outcome = Result<(), Box<dyn std::error::Error>>;

#[test]
fn recorded_java_fields_keep_first_spelling_and_value_order() -> Outcome {
    let cases = include_str!("../../../fixtures/responseheaders.jsonl");
    for index in [6, 14, 16, 18] {
        let case: Value = serde_json::from_str(cases.lines().nth(index).ok_or("case")?)?;
        let section = format!("{}\r\n\r\n", case["block"].as_str().ok_or("block")?);
        let wire = format!("{section}NEXT");
        for capacity in [1, 2, 7, 1024] {
            let mut reader = BufReader::with_capacity(capacity, wire.as_bytes());
            let headers = read(&mut reader, section.len())?;
            assert_eq!(serde_json::to_value(headers.entries())?, case["entries"]);
            let mut suffix = String::new();
            reader.read_to_string(&mut suffix)?;
            assert_eq!(suffix, "NEXT");
        }
    }
    Ok(())
}

#[test]
fn empty_and_exact_wire_limits() -> Outcome {
    let mut input = &b"\r\nNEXT"[..];
    assert_eq!(read(&mut input, 2)?.entries(), []);
    assert_eq!(input, b"NEXT");
    let wire = b"X:a\r\n\r\nNEXT";
    for limit in 0..7 {
        let mut input = &wire[..];
        assert_eq!(read(&mut input, limit), Err(Error::TooLarge));
        assert_eq!(input, &wire[limit..]);
    }
    Ok(())
}

#[test]
fn first_colon_delimits_and_ows_is_trimmed() -> Outcome {
    let mut input = &b"X:a: b\t\r\nx:\t\xff\r\nY:\r\n\r\n"[..];
    let headers = read(&mut input, usize::MAX)?;
    assert_eq!(headers.all("x"), ["a: b", "ÿ"]);
    assert_eq!(headers.get("Y"), Some(""));
    Ok(())
}

#[test]
fn rejects_truncation_and_malformed_lines() {
    for wire in ["", "\r", "X:a", "X:a\r\n", "X:a\r\n\r"] {
        assert_eq!(read(&mut wire.as_bytes(), 64), Err(Error::Truncated));
    }
    for wire in [
        "\n",
        "X:a\n\r\n",
        "X:a\r\n\n",
        "X:a\rb\r\n",
        "missing\r\n",
        ":a\r\n",
        "X :a\r\n",
        " X:a\r\n",
        "X:a\r\n\tfold\r\n",
        "A/B:a\r\n",
        "X:a\0\r\n",
        "X:\x7f\r\n",
    ] {
        let wire = format!("{wire}\r\nNEXT");
        assert_eq!(
            read(&mut wire.as_bytes(), 64),
            Err(Error::Malformed),
            "{wire:?}"
        );
    }
}

#[test]
fn rejects_framing_and_connection_fields_case_insensitively() {
    for name in [
        "Content-Length",
        "TRANSFER-encoding",
        "hOSt",
        "Connection",
        "Trailer",
        "TE",
        "Upgrade",
        "Keep-Alive",
        "Proxy-Connection",
    ] {
        let wire = format!("X: ok\r\n{name}: value\r\n\r\nNEXT");
        let mut input = wire.as_bytes();
        assert_eq!(read(&mut input, 128), Err(Error::Forbidden));
        assert_eq!(input, b"\r\nNEXT");
    }
}
