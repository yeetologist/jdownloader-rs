use jd_form::chunked::{Error, decode};
use serde_json::Value;

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

fn unhex(text: &str) -> Outcome<Vec<u8>> {
    let mut bytes = Vec::new();
    for index in (0..text.len()).step_by(2) {
        bytes.push(u8::from_str_radix(
            text.get(index..index + 2).ok_or("hex")?,
            16,
        )?);
    }
    Ok(bytes)
}

fn replay(text: &str) -> Outcome<usize> {
    let mut count = 0;
    for line in text.lines() {
        let row: Value = serde_json::from_str(line)?;
        let input = unhex(row[0].as_str().ok_or("input")?)?;
        let limit = usize::try_from(row[1].as_u64().ok_or("limit")?)?;
        let data = unhex(row[2].as_str().ok_or("data")?)?;
        let error = row[3].as_str();
        let valid = row[4].as_bool().ok_or("eof")?;
        let result = decode(&input, limit);
        if data.len() > limit {
            assert_eq!(result, Err(Error::Limit(limit)), "{line}");
            continue;
        }
        match (error, valid) {
            (None, true) => assert_eq!(result, Ok(data), "{line}"),
            (Some("java.io.IOException"), _) => assert_eq!(result, Err(Error::Malformed), "{line}"),
            (Some("java.io.EOFException"), _) => {
                assert_eq!(result, Err(Error::Truncated), "{line}");
            }
            (None, false) => assert!(
                matches!(result, Err(Error::Truncated | Error::Malformed)),
                "{line}"
            ),
            (Some(other), _) => return Err(other.into()),
        }
        count += 1;
    }
    Ok(count)
}

#[test]
fn saved_fixture() -> Outcome<()> {
    let text = include_str!("../../../fixtures/chunked.jsonl");
    assert!(replay(text)? > 0);
    assert_eq!(text.lines().count(), 245);
    Ok(())
}

#[test]
fn optional_cases() -> Outcome<()> {
    if let Ok(path) = std::env::var("JD_CHUNKED_CASES") {
        let text = std::fs::read_to_string(path)?;
        assert!(replay(&text)? > 0);
    }
    Ok(())
}

#[test]
fn bounded_and_malformed() {
    let body = b"4;x=y\r\nWiki\r\n5\r\npedia\r\nE\r\n in\r\n\r\nchunks.\r\n0\r\n\r\n";
    assert_eq!(
        decode(body, 23).as_deref(),
        Ok(&b"Wikipedia in\r\n\r\nchunks."[..])
    );
    assert_eq!(decode(body, 22), Err(Error::Limit(22)));
    assert_eq!(decode(b"7fffffff\r\nab", 1 << 20), Err(Error::Truncated));
    assert_eq!(decode(b"g\r\n", 8), Err(Error::Malformed));
    assert_eq!(decode(b"0\r\n", 8), Err(Error::Truncated));
}
