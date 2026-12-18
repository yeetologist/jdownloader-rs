use jd_form::brotlidecode::{Error, decode};

fn bytes(hex: &str) -> Result<Vec<u8>, std::num::ParseIntError> {
    (0..hex.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&hex[index..index + 2], 16))
        .collect()
}

fn check(line: &str) -> Result<(), Box<dyn std::error::Error>> {
    let (status, input, expected): (String, String, String) = serde_json::from_str(line)?;
    let actual = decode(&bytes(&input)?, 1 << 20);
    match status.as_str() {
        "ok" => assert_eq!(actual, Ok(bytes(&expected)?), "{line}"),
        _ => assert!(actual.is_err(), "{line}"),
    }
    Ok(())
}

#[test]
fn replay_java_brotli_streams() {
    let fixed = include_str!("../../../fixtures/brotlidecode.jsonl");
    assert_eq!(fixed.lines().count(), 365);
    let fresh = std::env::var_os("JD_BROTLIDECODE_CASES")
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
fn enforces_output_limit() {
    let mut stream = vec![0x21, 0x10, 0x00, 0x04];
    stream.extend_from_slice(b"hello");
    stream.push(0x03);
    assert_eq!(decode(&stream, 5), Ok(b"hello".to_vec()));
    assert_eq!(decode(&stream, 4), Err(Error::LimitExceeded));
    assert_eq!(decode(&[0x06], 0), Ok(Vec::new()));
}

#[test]
fn rejects_invalid_streams() {
    assert_eq!(decode(&[], 16), Err(Error::Empty));
    assert_eq!(decode(&[0xff], 16), Err(Error::Malformed));
    assert_eq!(decode(&stream_truncated(), 16), Err(Error::Malformed));
    assert!(decode(b"plain text", 16).is_err());
}

fn stream_truncated() -> Vec<u8> {
    vec![0x21, 0x10, 0x00, 0x04, b'h', b'e']
}
