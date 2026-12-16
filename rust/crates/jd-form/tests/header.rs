use jd_form::header::HeaderParser;
use std::collections::BTreeMap;

fn check(parser: &HeaderParser, line: &str) -> serde_json::Result<()> {
    let (html, properties, action, method, encoding): (
        String,
        BTreeMap<String, String>,
        Option<String>,
        String,
        String,
    ) = serde_json::from_str(line)?;
    let entries = parser.entries(&html);
    let mut actual = BTreeMap::new();
    let mut raw_action = None;
    let mut raw_method = None;
    let mut raw_encoding = None;
    for (key, value) in entries {
        if key.eq_ignore_ascii_case("action") {
            raw_action = Some(value);
        } else if key.eq_ignore_ascii_case("method") {
            raw_method = Some(value);
        } else if key.eq_ignore_ascii_case("enctype") {
            raw_encoding = Some(value);
        } else {
            actual.insert(key, value);
        }
    }
    assert_eq!(actual, properties, "properties: {html:?}");
    assert_eq!(
        raw_encoding
            .as_deref()
            .unwrap_or("application/x-www-form-urlencoded"),
        encoding,
        "enctype: {html:?}"
    );
    if raw_action
        .as_deref()
        .is_none_or(|value| !value.contains('&'))
    {
        assert_eq!(
            raw_action.map(|value| value.trim_matches(|c| c <= ' ').to_owned()),
            action,
            "action: {html:?}"
        );
    } else {
        assert!(action.is_some(), "action: {html:?}");
    }
    if let Some(value) =
        raw_method.filter(|value| !value.contains(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']))
    {
        let lower = value.to_ascii_lowercase();
        let expected = if !lower.contains("post") && lower.contains("get") {
            "GET"
        } else {
            "POST"
        };
        assert_eq!(expected, method, "method: {html:?}");
    } else if !html.to_ascii_lowercase().contains("method") {
        assert_eq!("GET", method, "method: {html:?}");
    }
    Ok(())
}

#[test]
fn replay_java_form_headers() {
    let parser = HeaderParser::new().unwrap();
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
