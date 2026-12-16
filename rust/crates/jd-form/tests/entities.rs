use jd_form::entities::{Error, decode, try_decode};
use serde_json::Value;

#[test]
fn replay_java_entities() {
    let text = |value: &Value| match value {
        Value::String(text) => text.clone(),
        Value::Object(map) => {
            let units: Vec<u16> = map["$utf16"]
                .as_array()
                .unwrap()
                .iter()
                .map(|unit| u16::try_from(unit.as_u64().unwrap()).unwrap())
                .collect();
            String::from_utf16_lossy(&units)
        }
        other => panic!("unexpected {other}"),
    };
    let fixed = include_str!("../../../fixtures/entities.jsonl");
    assert_eq!(fixed.lines().count(), 1096);
    let fresh = std::env::var_os("JD_ENTITIES_CASES")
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
        let case: Value = serde_json::from_str(line).unwrap();
        let input = text(&case[0]);
        let actual = try_decode(&input);
        match case[2].as_str() {
            None => {
                let expected = text(&case[1]);
                assert_eq!(actual, Ok(expected.clone()), "{line}");
                assert_eq!(decode(&input), expected, "{line}");
            }
            Some("NumberFormatException") => assert_eq!(actual, Err(Error::NumberFormat), "{line}"),
            Some("IllegalArgumentException") => {
                assert_eq!(actual, Err(Error::IllegalArgument), "{line}");
            }
            Some(other) => panic!("unexpected {other}"),
        }
    }
}

#[test]
fn decode_keeps_input_when_java_throws() {
    assert_eq!(decode("&#;"), "&#;");
    assert_eq!(decode("&#x110000;"), "&#x110000;");
}
