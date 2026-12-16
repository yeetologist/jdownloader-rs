use jd_form::DocumentParser;

#[test]
fn reject_invalid_actions_even_before_overrides() {
    let parser = DocumentParser::new().unwrap();
    let cases = include_str!("../../../fixtures/document-errors.jsonl");
    assert_eq!(cases.lines().count(), 5);
    for line in cases.lines() {
        let (html, expected): (String, String) = serde_json::from_str(line).unwrap();
        let actual = match parser.forms(&html).err().unwrap() {
            jd_form::entities::Error::NumberFormat => "NumberFormatException",
            jd_form::entities::Error::IllegalArgument => "IllegalArgumentException",
            jd_form::entities::Error::UnpairedSurrogate => panic!("unexpected surrogate"),
        };
        assert_eq!(actual, expected, "{line}");
    }
}
