use jd_form::disposition::filename;

#[test]
fn java_filenames() {
    let fresh = std::env::var_os("JD_DISPOSITION_CASES")
        .map(std::fs::read_to_string)
        .transpose()
        .unwrap()
        .unwrap_or_default();
    let fixed = include_str!("../../../fixtures/disposition.jsonl");
    assert_eq!(fixed.lines().count(), 307);
    for line in fixed.lines().chain(fresh.lines()) {
        let (header, expected): (String, Option<String>) = serde_json::from_str(line).unwrap();
        assert_eq!(filename(Some(&header)), expected, "{header:?}");
    }
    assert_eq!(filename(None), None);
}
