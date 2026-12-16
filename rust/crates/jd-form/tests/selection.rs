use jd_form::{FieldParser, submit::preferred_submit};

#[test]
fn select_from_parsed_html() {
    let parser = FieldParser::new().unwrap();
    let recorded = include_str!("../../../fixtures/selection.jsonl");
    let fresh = std::env::var_os("JD_SELECTION_CASES")
        .map(std::fs::read_to_string)
        .transpose()
        .unwrap();
    for cases in std::iter::once(recorded).chain(fresh.as_deref()) {
        assert_eq!(cases.lines().count(), 256);
        for line in cases.lines() {
            let (html, index): (String, i32) = serde_json::from_str(line).unwrap();
            let parsed = parser.parse_detailed_fields(&html);
            let controls: Vec<_> = parsed
                .iter()
                .map(|f| (&f.field, f.is_submit_type()))
                .collect();
            assert_eq!(
                preferred_submit(&controls, None),
                usize::try_from(index).ok(),
                "{html}"
            );
        }
    }
}
