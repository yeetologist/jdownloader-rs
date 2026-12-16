use jd_form::filebytes::write;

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
fn replay_java_file_parts() {
    let fixed = include_str!("../../../fixtures/filebytes.jsonl");
    assert_eq!(fixed.lines().count(), 407);
    let fresh = std::env::var_os("JD_FILEBYTES_CASES")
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
fn writes_buffer_boundary_lengths_whole() {
    for length in [0, 1023, 1024, 1025, 2049] {
        let data: Vec<u8> = (0..=u8::MAX).cycle().take(length).collect();
        let output = write("--b", "f", "a.bin", "x/y", &data);
        let header = format!(
            "--b\r\nContent-Disposition: form-data; name=\"f\"; filename=\"a.bin\"\r\nContent-Type: x/y\r\nContent-Length: {length}\r\n\r\n"
        );
        assert_eq!(&output[..header.len()], header.as_bytes());
        assert_eq!(&output[header.len()..output.len() - 2], &data[..]);
        assert!(output.ends_with(b"\r\n"));
    }
}
