use jd_form::status::{allowed, build, has_allowed, is_ok};
use serde_json::{Value, json};

type Case = (
    i32,
    Option<Vec<i32>>,
    Vec<i32>,
    Value,
    Value,
    Vec<i32>,
    Value,
    bool,
);

fn check(line: &str) -> Result<(), Box<dyn std::error::Error>> {
    let (code, existing, add, ok, allow, built, has, has_built): Case = serde_json::from_str(line)?;
    let null_codes = json!("error:IllegalArgumentException:codes==null");
    let null_array = Value::from(
        "error:NullPointerException:Cannot read the array length because \"<local3>\" is null",
    );
    let (ok_actual, allow_actual, has_actual) = match &existing {
        Some(codes) => (
            json!(is_ok(code, codes)),
            json!(allowed(code, codes)),
            json!(has_allowed(code, codes)),
        ),
        None => (null_codes.clone(), null_codes, null_array),
    };
    assert_eq!(ok_actual, ok, "ok: {line}");
    assert_eq!(allow_actual, allow, "allowed: {line}");
    assert_eq!(has_actual, has, "has: {line}");
    let combined = build(existing.as_deref(), &add);
    assert_eq!(combined, built, "build: {line}");
    assert_eq!(has_allowed(code, &combined), has_built, "has built: {line}");
    Ok(())
}

#[test]
fn replay_java_status() {
    let fixed = include_str!("../../../fixtures/status.jsonl");
    assert_eq!(fixed.lines().count(), 883);
    let fresh = std::env::var_os("JD_STATUS_CASES")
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
fn wildcard_and_success_range() {
    assert!(is_ok(399, &[]));
    assert!(!is_ok(400, &[]));
    assert!(is_ok(500, &[-1]));
    assert!(!has_allowed(500, &[-1]));
    assert_eq!(build(None, &[404, 404, -1]), vec![-1, 404]);
}
