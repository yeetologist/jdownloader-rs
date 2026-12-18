use jd_form::bodymode::{Mode, mode};
use jd_form::redirect::Method;
use serde_json::Value;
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

fn length(header: Option<&str>) -> Result<Option<u64>, ()> {
    let Some(text) = header.map(|text| text.trim_matches(|c| c <= ' ')) else {
        return Ok(None);
    };
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(None);
    }
    match text.parse::<i64>() {
        Ok(value) => Ok(u64::try_from(value).ok()),
        Err(_) => Err(()),
    }
}

fn body(mode: Mode, input: &[u8]) -> Vec<u8> {
    match mode {
        Mode::Empty | Mode::Chunked => Vec::new(),
        Mode::Fixed(limit) => input
            .iter()
            .take(usize::try_from(limit).unwrap_or(usize::MAX))
            .copied()
            .collect(),
        Mode::UntilEof => input.to_vec(),
    }
}

fn replay(text: &str) -> Outcome<usize> {
    let mut count = 0;
    for line in text.lines() {
        let row: Value = serde_json::from_str(line)?;
        let case = &row[0];
        let method = match case[0].as_str() {
            Some("HEAD") => Method::Head,
            Some("POST") => Method::Post,
            _ => Method::Get,
        };
        let status = i32::try_from(case[1].as_i64().ok_or("status")?)?;
        let chunked = case[3].as_bool().ok_or("chunked")?;
        let input = unhex(case[4].as_str().ok_or("body")?)?;
        let parsed = if method == Method::Head || chunked {
            Ok(None)
        } else {
            length(case[2].as_str())
        };
        let Ok(parsed) = parsed else {
            assert_eq!(row[2], "java.lang.NumberFormatException", "{line}");
            assert!(row[1].is_null(), "{line}");
            count += 1;
            continue;
        };
        let selected = mode(method, status, parsed, chunked);
        assert!(row[2].is_null(), "{line}");
        if selected == Mode::Chunked {
            assert!(row[1].is_null(), "{line}");
        } else {
            assert_eq!(row[1], hex(&body(selected, &input)), "{line}");
        }
        count += 1;
    }
    Ok(count)
}

#[test]
fn saved_fixture() -> Outcome<()> {
    let text = include_str!("../../../fixtures/bodymode.jsonl");
    assert_eq!(replay(text)?, 336);
    Ok(())
}

#[test]
fn optional_cases() -> Outcome<()> {
    if let Ok(path) = std::env::var("JD_BODYMODE_CASES") {
        let text = std::fs::read_to_string(path)?;
        assert!(replay(&text)? > 0);
    }
    Ok(())
}

#[test]
fn precedence() {
    assert_eq!(mode(Method::Head, 200, Some(5), true), Mode::Empty);
    assert_eq!(mode(Method::Get, 204, Some(3), false), Mode::Fixed(3));
    assert_eq!(mode(Method::Get, 204, None, false), Mode::Empty);
    assert_eq!(mode(Method::Get, 304, None, false), Mode::UntilEof);
    assert_eq!(mode(Method::Post, 204, Some(3), true), Mode::Chunked);
}
