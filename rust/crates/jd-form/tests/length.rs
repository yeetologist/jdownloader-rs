use jd_form::length::{Error, complete, content_length};
use serde_json::Value;

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

fn check(result: Result<i64, Error>, value: &Value, error: &Value, line: &str) {
    match result {
        Ok(number) => {
            assert_eq!(value.as_i64(), Some(number), "{line}");
            assert!(error.is_null(), "{line}");
        }
        Err(other) => {
            assert!(matches!(other, Error::Overflow(_)), "{other} {line}");
            assert_eq!(error, "java.lang.NumberFormatException", "{line}");
            assert!(value.is_null(), "{line}");
        }
    }
}

fn replay(text: &str) -> Outcome<usize> {
    let mut count = 0;
    for line in text.lines() {
        let row: Value = serde_json::from_str(line)?;
        let status = i32::try_from(row[0].as_i64().ok_or("status")?)?;
        let length = row[1].as_str();
        let range = row[2].as_str();
        check(content_length(length), &row[3], &row[4], line);
        check(complete(status, length, range), &row[5], &row[6], line);
        count += 1;
    }
    Ok(count)
}

#[test]
fn saved_fixture() -> Outcome<()> {
    let text = include_str!("../../../fixtures/length.jsonl");
    assert_eq!(replay(text)?, 1568);
    Ok(())
}

#[test]
fn optional_cases() -> Outcome<()> {
    if let Ok(path) = std::env::var("JD_LENGTH_CASES") {
        let text = std::fs::read_to_string(path)?;
        assert!(replay(&text)? > 0);
    }
    Ok(())
}
