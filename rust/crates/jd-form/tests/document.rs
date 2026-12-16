use jd_form::{DocumentParser, ParsedForm, method::Method};
use serde_json::{Value, json};

fn snapshot(form: &ParsedForm, base: &str) -> Result<Value, jd_form::action::Error> {
    let method = match form.method {
        Method::Get => "GET",
        Method::Post => "POST",
    };
    let fields: Vec<_> = form
        .fields
        .iter()
        .map(|parsed| {
            let field = &parsed.field;
            json!([field.key, field.value, field.disabled])
        })
        .collect();
    Ok(json!([
        form.html,
        form.action,
        form.resolved_action(Some(base))?,
        method,
        form.encoding,
        form.properties.get("id"),
        fields
    ]))
}

#[test]
fn replay_document_forms() {
    let parser = DocumentParser::new().unwrap();
    let fresh = std::env::var_os("JD_DOCUMENT_CASES")
        .map(std::fs::read_to_string)
        .transpose()
        .unwrap();
    let recorded = include_str!("../../../fixtures/document.jsonl");
    for cases in std::iter::once(recorded).chain(fresh.as_deref()) {
        assert_eq!(cases.lines().count(), 256);
        for line in cases.lines() {
            let (html, base, expected): (String, String, Vec<Value>) =
                serde_json::from_str(line).unwrap();
            let actual: Vec<_> = parser
                .forms(&html)
                .unwrap()
                .iter()
                .map(|f| snapshot(f, &base))
                .collect::<Result<_, _>>()
                .unwrap();
            assert_eq!(actual, expected, "{line}");
        }
    }
}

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
