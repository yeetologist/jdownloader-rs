use jd_form::{FieldParser, InputField};
use serde_json::{Value, json};

fn snapshot(field: &InputField) -> Value {
    json!([field.key, field.value, field.disabled])
}

#[test]
fn replay_java_parsers() {
    let parser = FieldParser::new().unwrap();
    let fixed = include_str!("../../../fixtures/parser.jsonl");
    let mixed = include_str!("../../../fixtures/parser-mixed.jsonl");
    assert_eq!(mixed.lines().count(), 174);
    assert_eq!(fixed.lines().count(), 296);
    let fresh = std::env::var_os("JD_PARSER_CASES")
        .map(std::fs::read_to_string)
        .transpose()
        .unwrap();
    if let Some(cases) = &fresh {
        assert_eq!(cases.lines().count(), 256);
    }
    for line in fixed
        .lines()
        .chain(mixed.lines())
        .chain(fresh.as_deref().unwrap_or_default().lines())
    {
        let (html, single, fields): (String, Value, Vec<Value>) =
            serde_json::from_str(line).unwrap();
        assert_eq!(
            snapshot(&parser.parse_field(&html)),
            single,
            "InputField.parse: {html}"
        );
        let form = parser.parse_fields(&html);
        assert_eq!(
            form.fields().iter().map(snapshot).collect::<Vec<_>>(),
            fields,
            "Form.parseInputFields: {html}"
        );
    }
}
