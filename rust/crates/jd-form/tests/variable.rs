use jd_form::variable::write;

type Case = (String, String, Option<String>, (String, Vec<u8>));

fn check(line: &str) -> Result<(), Box<dyn std::error::Error>> {
    let (boundary, key, value, (status, bytes)): Case = serde_json::from_str(line)?;
    assert_eq!(status, "ok", "{line}");
    assert_eq!(
        write(&boundary, &key, value.as_deref()),
        bytes,
        "{boundary:?} {key:?} {value:?}"
    );
    Ok(())
}

#[test]
fn replay_java_variable_parts() {
    let fixed = include_str!("../../../fixtures/variable.jsonl");
    assert_eq!(fixed.lines().count(), 424);
    let fresh = std::env::var_os("JD_VARIABLE_CASES")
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
fn writes_null_as_empty_without_closing_delimiter() {
    assert_eq!(
        write("--b", "é", None),
        "--b\r\nContent-Disposition: form-data; name=\"é\"\r\n\r\n\r\n".as_bytes()
    );
}
