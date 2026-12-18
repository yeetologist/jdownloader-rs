use jd_form::{CHECKED, DISABLED, FieldParser, ParsedField, TYPE_VALUE};
use serde_json::{Value, json};

const ATTRIBUTES: [&str; 12] = [
    "name",
    "type",
    "value",
    "id",
    "class",
    "src",
    "rows",
    "data-x",
    "placeholder",
    "onclick",
    "required",
    "selected",
];

fn snapshot(parsed: &ParsedField) -> Value {
    let kind = &parsed.element_type;
    let attributes: Vec<_> = ATTRIBUTES.iter().map(|key| parsed.property(key)).collect();
    json!([
        parsed.field.key,
        parsed.field.value,
        parsed.field.disabled,
        kind.element_kind().name(),
        kind.element(),
        kind.kind(),
        parsed.is_submit_type(),
        [
            parsed.property(TYPE_VALUE),
            parsed.property(CHECKED),
            parsed.property(DISABLED)
        ],
        parsed.select_options(),
        attributes,
    ])
}

#[test]
fn replay_java_metadata() {
    let parser = FieldParser::new().unwrap();
    let fixed = include_str!("../../../fixtures/metadata.jsonl");
    assert_eq!(fixed.lines().count(), 294);
    let fresh = std::env::var_os("JD_METADATA_CASES")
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
        let (html, single, fields): (String, Value, Vec<Value>) =
            serde_json::from_str(line).unwrap();
        let parsed = parser.parse_detailed_field(&html);
        assert_eq!(snapshot(&parsed), single, "InputField.parse: {html}");
        assert_eq!(parsed.field, parser.parse_field(&html));
        let detailed = parser.parse_detailed_fields(&html);
        assert_eq!(
            detailed.iter().map(snapshot).collect::<Vec<_>>(),
            fields,
            "Form.parseInputFields: {html}"
        );
        let projected: Vec<_> = detailed.into_iter().map(|parsed| parsed.field).collect();
        assert_eq!(parser.parse_fields(&html).fields(), projected.as_slice());
    }
}
