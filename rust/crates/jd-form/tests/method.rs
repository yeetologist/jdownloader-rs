use jd_form::method::{Method, settings};

type Case = (Vec<(String, String)>, String, String);

fn check(line: &str) -> Result<(), serde_json::Error> {
    let (pairs, method, encoding): Case = serde_json::from_str(line)?;
    let (actual, actual_encoding) = settings(&pairs);
    let name = match actual {
        Method::Get => "GET",
        Method::Post => "POST",
    };
    assert_eq!(
        (name, actual_encoding),
        (method.as_str(), encoding),
        "{line}"
    );
    Ok(())
}

#[test]
fn replay_java_method_and_encoding() {
    let fixed = include_str!("../../../fixtures/method.jsonl");
    assert_eq!(fixed.lines().count(), 570);
    let fresh = std::env::var_os("JD_METHOD_CASES")
        .map(std::fs::read_to_string)
        .transpose()
        .unwrap();
    for line in fixed
        .lines()
        .chain(fresh.as_deref().unwrap_or_default().lines())
    {
        check(line).unwrap();
    }
}
