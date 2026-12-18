use jd_form::boundary::{Error, closing, content_type};
use serde_json::Value;

type Case = (
    String,
    String,
    Vec<Vec<Value>>,
    Option<String>,
    usize,
    Vec<u8>,
);

fn utf16(value: &Value) -> Vec<u16> {
    match value {
        Value::String(text) => text.encode_utf16().collect(),
        _ => serde_json::from_value(value["$utf16"].clone()).unwrap_or_default(),
    }
}

fn check(line: &str) -> Result<(), serde_json::Error> {
    let (encoding, boundary, calls, error, written, bytes): Case = serde_json::from_str(line)?;
    let body = closing(&boundary);
    assert_eq!(body, bytes, "closing: {boundary:?}");
    assert_eq!(body.len(), written, "written: {boundary:?}");
    assert_eq!(calls[0], [Value::from("method"), Value::from("POST")]);
    match content_type(&encoding, &boundary) {
        Ok(header) => {
            assert_eq!(error, None, "{boundary:?}");
            assert_eq!(calls.len(), 3, "{boundary:?}");
            assert_eq!(calls[1][0], "Content-Type");
            assert_eq!(
                utf16(&calls[1][1]),
                header.encode_utf16().collect::<Vec<_>>()
            );
            assert_eq!(calls[2][0], "Content-Length");
            assert_eq!(calls[2][1], Value::from(body.len().to_string()));
        }
        Err(Error::TooShort) => {
            assert_eq!(
                error.as_deref(),
                Some("java.lang.StringIndexOutOfBoundsException"),
                "{boundary:?}"
            );
            assert_eq!(calls.len(), 1, "{boundary:?}");
        }
        Err(Error::SplitSurrogate) => {
            assert_eq!(error, None, "{boundary:?}");
            assert_eq!(calls.len(), 3, "{boundary:?}");
            let mut expected: Vec<u16> = format!("{encoding}; boundary=").encode_utf16().collect();
            expected.extend(boundary.encode_utf16().skip(2));
            assert_eq!(utf16(&calls[1][1]), expected, "{boundary:?}");
            assert!(char::decode_utf16(expected).any(|unit| unit.is_err()));
            assert_eq!(calls[2][1], Value::from(body.len().to_string()));
        }
    }
    Ok(())
}

#[test]
fn replay_java_boundary_cases() {
    let fixed = include_str!("../../../fixtures/boundary.jsonl");
    assert_eq!(fixed.lines().count(), 396);
    let fresh = std::env::var_os("JD_BOUNDARY_CASES")
        .map(std::fs::read_to_string)
        .transpose()
        .unwrap();
    if let Some(cases) = &fresh {
        assert_eq!(cases.lines().count(), 256);
    }
    for line in fixed
        .lines()
        .chain(fresh.as_deref().unwrap_or_default().lines())
    {
        check(line).unwrap();
    }
}

#[test]
fn closing_for_empty_and_nonempty() {
    assert_eq!(closing(""), b"--\r\n");
    assert_eq!(closing("--ab"), b"--ab--\r\n");
    assert_eq!(content_type("m", "--ab"), Ok("m; boundary=ab".to_owned()));
    assert_eq!(content_type("m", "-"), Err(Error::TooShort));
    assert_eq!(content_type("m", "é😀"), Err(Error::SplitSurrogate));
}
