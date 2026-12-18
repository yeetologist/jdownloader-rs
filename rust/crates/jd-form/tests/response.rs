use jd_form::response::{Error, parse};
use serde_json::{Value, json};
use std::fmt::Write;

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

fn unhex(text: &str) -> Outcome<Vec<u8>> {
    (0..text.len())
        .step_by(2)
        .map(|i| Ok(u8::from_str_radix(&text[i..i + 2], 16)?))
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, b| {
        let _ = write!(text, "{b:02x}");
        text
    })
}

fn replay(text: &str) -> Outcome<usize> {
    let mut count = 0;
    for line in text.lines() {
        let row: Value = serde_json::from_str(line)?;
        let input = unhex(row[0].as_str().unwrap_or_default())?;
        match parse(&input) {
            Ok(response) => {
                let actual = json!([
                    response.status,
                    response.message.unwrap_or_default(),
                    response.header_block,
                    hex(&response.body)
                ]);
                assert_eq!(actual, row[1], "{line}");
                assert!(row[2].is_null(), "{line}");
            }
            Err(error) => {
                let expected = match error {
                    Error::Status(_) | Error::ContentLength(_) => "java.lang.NumberFormatException",
                    Error::Empty => {
                        "org.appwork.utils.net.httpconnection.HTTPConnectionImpl$EmptyHttpResponseException"
                    }
                    Error::Chunked => "chunked",
                };
                assert_eq!(row[2], expected, "{line}");
                assert!(row[1].is_null(), "{line}");
            }
        }
        count += 1;
    }
    Ok(count)
}

#[test]
fn saved_fixture() -> Outcome<()> {
    let text = include_str!("../../../fixtures/response.jsonl");
    assert_eq!(replay(text)?, 197);
    Ok(())
}

#[test]
fn optional_cases() -> Outcome<()> {
    if let Ok(path) = std::env::var("JD_RESPONSE_CASES") {
        let text = std::fs::read_to_string(path)?;
        assert!(replay(&text)? > 0);
    }
    Ok(())
}

#[test]
fn bounded_errors() {
    assert_eq!(parse(b""), Err(Error::Empty));
    assert_eq!(
        parse(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"),
        Err(Error::Chunked)
    );
}
