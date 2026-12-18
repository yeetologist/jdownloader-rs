use jd_form::{FieldParser, FormPart, form_data, submit::set_preferred_submit};
use serde_json::{Value, json};

fn snapshot(part: &FormPart) -> Value {
    match part {
        FormPart::Variable { key, value } => json!(["VARIABLE", key, value, null]),
        FormPart::File(f) => json!(["FILE", f.key, f.filename, f.path]),
    }
}

#[test]
fn replay_mixed_parts() {
    let parser = FieldParser::new().unwrap();
    let fresh = std::env::var_os("JD_PARTS_CASES")
        .map(std::fs::read_to_string)
        .transpose()
        .unwrap();
    let recorded = include_str!("../../../fixtures/parts.jsonl");
    for cases in std::iter::once(recorded).chain(fresh.as_deref()) {
        assert_eq!(cases.lines().count(), 256);
        for line in cases.lines() {
            let (html, index, expected): (String, i32, Vec<Value>) =
                serde_json::from_str(line).unwrap();
            let mut fields = parser.parse_detailed_fields(&html);
            for parsed in &mut fields {
                if parsed.element_type.is_file() && parsed.field.key.as_deref() == Some("f") {
                    parsed.field.value = Some("synthetic/one.txt".to_owned());
                    parsed.field.disabled = false;
                }
            }
            let controls: Vec<_> = fields
                .iter()
                .map(|f| (&f.field, f.is_submit_type()))
                .collect();
            let preferred = set_preferred_submit(&controls, None, usize::try_from(index).ok());
            let parts = form_data(&fields, preferred);
            assert_eq!(
                parts.iter().map(snapshot).collect::<Vec<_>>(),
                expected,
                "{line}"
            );
        }
    }
}
