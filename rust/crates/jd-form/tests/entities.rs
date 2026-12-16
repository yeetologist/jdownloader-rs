use jd_form::entities::{Error, decode_utf16, try_decode};
use serde_json::Value;

#[test]
fn replay_java_entities() {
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
        let input = case[0].as_str().unwrap();
        let actual = try_decode(input);
        match case[2].as_str() {
            None => {
                if let Some(units) = case[1]["$utf16"].as_array() {
                    let expected: Vec<_> = units
                        .iter()
                        .map(|unit| u16::try_from(unit.as_u64().unwrap()).unwrap())
                        .collect();
                    assert_eq!(decode_utf16(input), Ok(expected), "{line}");
                    assert_eq!(actual, Err(Error::UnpairedSurrogate), "{line}");
                } else {
                    assert_eq!(actual.as_deref(), Ok(case[1].as_str().unwrap()), "{line}");
                }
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
fn reject_malformed_entities() {
    assert_eq!(try_decode("&#;"), Err(Error::NumberFormat));
    assert_eq!(try_decode("&#x110000;"), Err(Error::IllegalArgument));
}
