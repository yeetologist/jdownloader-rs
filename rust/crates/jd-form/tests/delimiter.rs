use jd_form::delimiter::{Error, MAX_LENGTH, PREFIX, RANDOM_MAX, RANDOM_MIN, compose, generate};
use serde_json::{Value, json};

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

fn shape(boundary: &str) -> Value {
    let ascii = boundary.bytes().all(|b| (0x21..0x7f).contains(&b));
    let dashes = boundary.bytes().take_while(|&b| b == b'-').count();
    let rest = &boundary[dashes..];
    let numeric = !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit());
    let millis = numeric && rest.len() >= 29;
    let random = millis
        && rest[13..28]
            .parse::<u64>()
            .is_ok_and(|value| (RANDOM_MIN..RANDOM_MAX).contains(&value));
    let excluded = boundary.len() - 2;
    json!([
        dashes,
        ascii,
        numeric,
        millis,
        random,
        (48..=MAX_LENGTH).contains(&excluded)
    ])
}

fn replay(text: &str) -> Outcome<usize> {
    let mut count = 0;
    for line in text.lines() {
        let row: Value = serde_json::from_str(line)?;
        let url = row[1].as_str().unwrap_or_default();
        if row[3].is_null() {
            let delimiter = generate()?;
            assert_eq!(shape(&delimiter), row[2], "{line}");
            assert!(delimiter.starts_with("--"));
            assert!(url.contains("://"), "{line}");
        } else {
            assert_eq!(row[3], "java.net.MalformedURLException", "{line}");
            assert!(row[2].is_null(), "{line}");
            assert!(!url.contains("://"), "{line}");
        }
        count += 1;
    }
    Ok(count)
}

#[test]
fn saved_fixture() -> Outcome<()> {
    let text = include_str!("../../../fixtures/delimiter.jsonl");
    assert_eq!(replay(text)?, 84);
    Ok(())
}

#[test]
fn optional_cases() -> Outcome<()> {
    if let Ok(path) = std::env::var("JD_DELIMITER_CASES") {
        let text = std::fs::read_to_string(path)?;
        assert!(replay(&text)? > 0);
    }
    Ok(())
}

#[test]
fn injected_components() -> Outcome<()> {
    let low = compose(1_700_000_000_000, RANDOM_MIN, 0)?;
    assert_eq!(low, format!("{PREFIX}17000000000001000000000000000"));
    let high = compose(9_999_999_999_999, RANDOM_MAX - 1, u64::MAX)?;
    assert_eq!(high.len() - 2, 67);
    assert_eq!(shape(&high), json!([21, true, true, true, true, true]));
    assert!(matches!(
        compose(1, RANDOM_MIN - 1, 0),
        Err(Error::RandomRange(_))
    ));
    assert!(matches!(
        compose(1, RANDOM_MAX, 0),
        Err(Error::RandomRange(_))
    ));
    assert!(matches!(
        compose(u64::MAX, RANDOM_MIN, u64::MAX),
        Err(Error::TooLong(74))
    ));
    assert!(compose(u64::MAX, RANDOM_MIN, 999_999_999_999_999).is_ok());
    Ok(())
}
