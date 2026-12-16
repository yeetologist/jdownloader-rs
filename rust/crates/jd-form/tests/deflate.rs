use jd_form::deflate::{Error, decode};

fn bytes(hex: &str) -> Result<Vec<u8>, std::num::ParseIntError> {
    (0..hex.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&hex[index..index + 2], 16))
        .collect()
}

fn check(line: &str) -> Result<(), Box<dyn std::error::Error>> {
    let (input, result, output): (String, String, String) = serde_json::from_str(line)?;
    let actual = decode(&bytes(&input)?, usize::MAX);
    let expected = match result.as_str() {
        "ok" => Ok(bytes(&output)?),
        "eof" => Err(Error::Truncated),
        _ => Err(Error::Malformed),
    };
    assert_eq!(actual, expected, "{line}");
    Ok(())
}

#[test]
fn replay_java_inflater_cases() -> Result<(), Box<dyn std::error::Error>> {
    let fixed = include_str!("../../../fixtures/deflate.jsonl");
    assert_eq!(fixed.lines().count(), 443);
    fixed.lines().try_for_each(check)?;
    if let Ok(path) = std::env::var("JD_DEFLATE_CASES") {
        std::fs::read_to_string(path)?.lines().try_for_each(check)?;
    }
    Ok(())
}

#[test]
fn enforces_output_limit() -> Result<(), Box<dyn std::error::Error>> {
    let stream = bytes("789c4b4c4a0600024d0127")?;
    assert_eq!(decode(&stream, 3)?, b"abc");
    assert_eq!(decode(&stream, 2), Err(Error::OutputLimit));
    Ok(())
}

#[test]
fn rejects_truncated_and_malformed_input() {
    assert_eq!(decode(&[], 10), Err(Error::Truncated));
    assert_eq!(decode(&[0x78, 0x9c, 0x4b], 10), Err(Error::Truncated));
    assert_eq!(decode(&[0xff, 0xff, 0xff], 10), Err(Error::Malformed));
}
