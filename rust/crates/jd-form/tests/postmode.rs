use jd_form::postmode::{Mode, mode};
use serde_json::Value;

type Case = (
    Value,
    Option<usize>,
    Option<String>,
    Option<Vec<i8>>,
    Option<String>,
    String,
    Value,
);

fn check(line: &str) -> Result<(), Box<dyn std::error::Error>> {
    let (_, variables, text, bytes, kind, expected, calls): Case = serde_json::from_str(line)?;
    let bytes = bytes.map(|bytes| {
        bytes
            .into_iter()
            .map(|b| b.to_ne_bytes()[0])
            .collect::<Vec<_>>()
    });
    let (actual, length) = mode(variables, text.as_deref(), bytes.as_deref());
    let name = match actual {
        Mode::Variables => "VARIABLES",
        Mode::String => "STRING",
        Mode::Bytes => "BYTES",
        Mode::Nothing => "NOTHING",
    };
    assert_eq!(name, expected, "{line}");
    let mut headers = vec![serde_json::json!(["method", "POST"])];
    if let Some(kind) = kind {
        headers.push(serde_json::json!(["Content-Type", kind]));
    }
    headers.push(serde_json::json!(["Content-Length", length.to_string()]));
    assert_eq!(Value::Array(headers), calls, "{line}");
    Ok(())
}

#[test]
fn replay_java_post_modes() {
    let fixed = include_str!("../../../fixtures/postmode.jsonl");
    assert_eq!(fixed.lines().count(), 512);
    let fresh = std::env::var_os("JD_POSTMODE_CASES")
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
        check(line).unwrap();
    }
}

#[test]
fn precedence_prefers_variables_then_text_then_bytes() {
    assert_eq!(mode(Some(0), Some("x"), Some(&[1])), (Mode::Variables, 0));
    assert_eq!(mode(None, Some(" \u{1f}"), Some(&[1])), (Mode::Bytes, 1));
    assert_eq!(mode(None, Some(" é"), None), (Mode::String, 3));
    assert_eq!(mode(None, None, None), (Mode::Nothing, 0));
}
