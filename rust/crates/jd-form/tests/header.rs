use jd_form::{DocumentParser, header::HeaderParser, method::Method};
use std::collections::BTreeMap;

fn check(parser: &DocumentParser, line: &str) -> Result<(), Box<dyn std::error::Error>> {
    let (html, properties, action, method, encoding): (
        String,
        BTreeMap<String, String>,
        Option<String>,
        String,
        String,
    ) = serde_json::from_str(line)?;
    let parsed = parser.parse(html.clone())?;
    assert_eq!(
        parsed.properties.into_iter().collect::<BTreeMap<_, _>>(),
        properties,
        "properties: {html:?}"
    );
    assert_eq!(parsed.action, action, "action: {html:?}");
    assert_eq!(parsed.encoding, encoding, "enctype: {html:?}");
    let actual = match parsed.method {
        Method::Get => "GET",
        Method::Post => "POST",
    };
    assert_eq!(actual, method, "method: {html:?}");
    Ok(())
}

#[test]
fn replay_java_form_headers() {
    let parser = DocumentParser::new().unwrap();
    let fixed = include_str!("../../../fixtures/header.jsonl");
    assert_eq!(fixed.lines().count(), 309);
    let fresh = std::env::var_os("JD_HEADER_CASES")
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
        check(&parser, line).unwrap();
    }
}

#[test]
fn preserves_order_case_and_duplicates() {
    let parser = HeaderParser::new().unwrap();
    let entries = parser.entries("<form ACTION=a&amp;b id='1' Id=\"2\" id=3>");
    let expected = [("id", "1"), ("Id", "2"), ("ACTION", "a&amp;b"), ("id", "3")];
    assert_eq!(
        entries,
        expected.map(|(key, value)| (key.to_owned(), value.to_owned()))
    );
    assert_eq!(parser.entries("no form"), Vec::new());
}
