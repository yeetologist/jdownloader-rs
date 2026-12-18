use jd_form::headers::Headers;
use jd_form::inherit::merge;
use serde_json::Value;

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;
type Pairs = Vec<(String, String)>;

fn build(pairs: &Pairs) -> Headers {
    let mut headers = Headers::default();
    for (key, value) in pairs {
        headers.put(key, value);
    }
    headers
}

fn check(line: &str) -> Outcome<()> {
    let (request, browser, dominant, expected): (Pairs, Option<Pairs>, bool, Value) =
        serde_json::from_str(line)?;
    let mut headers = build(&request);
    let browser = browser.as_ref().map(build);
    merge(&mut headers, browser.as_ref(), dominant);
    let snapshot: Value = headers
        .iter()
        .map(|(key, value)| Value::from(vec![key, value]))
        .collect();
    let got = Value::from(vec![Value::from("ok"), snapshot]);
    assert_eq!(got, expected, "{line}");
    Ok(())
}

#[test]
fn replay_java_merge_headers() {
    let fixed = include_str!("../../../fixtures/inherit.jsonl");
    assert_eq!(fixed.lines().count(), 267);
    let fresh = std::env::var_os("JD_INHERIT_CASES")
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
fn dominant_browser_headers_replace_request_headers() {
    let mut request = Headers::default();
    request.put("Accept", "a");
    request.put("X-Synthetic", "1");
    let mut browser = Headers::default();
    browser.put("accept", "b");
    merge(&mut request, Some(&browser), true);
    assert_eq!(request.iter().collect::<Vec<_>>(), vec![("accept", "b")]);
    merge(&mut request, None, true);
    assert_eq!(request.len(), 1);
}
