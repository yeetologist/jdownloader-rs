use jd_form::{FieldParser, payload::included_indices, submit::set_preferred_submit};

type Case = (String, i64, Vec<(String, Option<String>)>);

#[test]
fn payload_matches_java_form_data() {
    let parser = FieldParser::new().unwrap();
    let recorded = include_str!("../../../fixtures/payload.jsonl");
    let fresh = std::env::var_os("JD_PAYLOAD_CASES")
        .map(std::fs::read_to_string)
        .transpose()
        .unwrap();
    for cases in std::iter::once(recorded).chain(fresh.as_deref()) {
        assert_eq!(cases.lines().count(), 256);
        for line in cases.lines() {
            let (html, choice, expected): Case = serde_json::from_str(line).unwrap();
            let parsed = parser.parse_detailed_fields(&html);
            let controls: Vec<_> = parsed
                .iter()
                .map(|f| (&f.field, f.is_submit_type()))
                .collect();
            let candidate = usize::try_from(choice)
                .ok()
                .filter(|index| *index < parsed.len());
            let stored =
                candidate.and_then(|index| set_preferred_submit(&controls, None, Some(index)));
            let payload: Vec<_> = included_indices(&parsed, stored)
                .into_iter()
                .map(|index| {
                    let field = &parsed[index].field;
                    (field.key.clone().unwrap(), field.value.clone())
                })
                .collect();
            assert_eq!(payload, expected, "{html} {choice}");
        }
    }
}
