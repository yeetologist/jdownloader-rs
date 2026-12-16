use jd_form::mediatype::{charset, content_type, try_charset};

fn check(line: &str) -> Result<(), Box<dyn std::error::Error>> {
    let (header, custom, expected_type, expected, error): (
        Option<String>,
        Option<String>,
        String,
        Option<String>,
        Option<String>,
    ) = serde_json::from_str(line)?;
    let header = header.as_deref();
    let custom = custom.as_deref();
    assert_eq!(content_type(header), expected_type, "type: {line}");
    assert_eq!(charset(header, custom), expected, "charset: {line}");
    let attempt = try_charset(header, custom);
    if let Some(error) = error {
        assert_eq!(error, "StringIndexOutOfBoundsException", "error: {line}");
        assert!(attempt.is_err(), "error: {line}");
    } else {
        assert_eq!(attempt, Ok(expected), "attempt: {line}");
    }
    Ok(())
}

#[test]
fn replay_java_media_type() {
    let fixed = include_str!("../../../fixtures/mediatype.jsonl");
    assert_eq!(fixed.lines().count(), 299);
    let fresh = std::env::var_os("JD_MEDIATYPE_CASES")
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
