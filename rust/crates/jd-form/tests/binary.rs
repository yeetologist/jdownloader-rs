use jd_form::binary::write;

fn bytes(hex: &str) -> Result<Vec<u8>, std::num::ParseIntError> {
    (0..hex.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&hex[index..index + 2], 16))
        .collect()
}

fn check(line: &str) -> Result<(), Box<dyn std::error::Error>> {
    let (boundary, key, filename, mime, data, expected): (
        String,
        String,
        String,
        String,
        String,
        String,
    ) = serde_json::from_str(line)?;
    assert_eq!(
        write(&boundary, &key, &filename, &mime, &bytes(&data)?),
        bytes(&expected)?,
        "{line}"
    );
    Ok(())
}

#[test]
fn replay_java_binary_parts() {
    let fixed = include_str!("../../../fixtures/binary.jsonl");
    assert_eq!(fixed.lines().count(), 402);
    let fresh = std::env::var_os("JD_BINARY_CASES")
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
fn writes_raw_bytes_without_closing_delimiter() {
    let output = write("--b", "f", "a.bin", "x/y", &[0, 0xff, b'\r']);
    let mut expected = b"--b\r\nContent-Disposition: form-data; name=\"f\"; filename=\"a.bin\"\r\nContent-Type: x/y\r\nContent-Length: 3\r\n\r\n".to_vec();
    expected.extend_from_slice(&[0, 0xff, b'\r', b'\r', b'\n']);
    assert_eq!(output, expected);
}
