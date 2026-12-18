use jd_form::responseheaders::ResponseHeaders;
use serde_json::Value;

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

fn entries(headers: &ResponseHeaders) -> Value {
    headers
        .entries()
        .iter()
        .map(|(key, values)| {
            Value::from(vec![
                key.as_deref().map_or(Value::Null, Value::from),
                Value::from(values.clone()),
            ])
        })
        .collect()
}

fn check(line: &str) -> Outcome<()> {
    let case: Value = serde_json::from_str(line)?;
    let block = case["block"].as_str().ok_or("block")?;
    if let Some(error) = case.get("error") {
        return Err(format!("unexpected Java error {error} for {block:?}").into());
    }
    let headers = ResponseHeaders::parse(block);
    assert_eq!(entries(&headers), case["entries"], "{block:?}");
    for query in case["queries"].as_array().ok_or("queries")? {
        let key = query[0].as_str().ok_or("key")?;
        let first = headers.get(key).map_or(Value::Null, Value::from);
        let all = headers.all(key);
        let all = if all.is_empty() {
            Value::Null
        } else {
            Value::from(all.to_vec())
        };
        assert_eq!(first, query[1], "{block:?} {key:?}");
        assert_eq!(all, query[2], "{block:?} {key:?}");
    }
    Ok(())
}

fn replay(text: &str) -> Outcome<usize> {
    let mut count = 0;
    for line in text.lines().filter(|line| !line.is_empty()) {
        check(line)?;
        count += 1;
    }
    Ok(count)
}

#[test]
fn recorded_java_cases_match() -> Outcome<()> {
    let text = include_str!("../../../fixtures/responseheaders.jsonl");
    assert_eq!(replay(text)?, 256);
    Ok(())
}

#[test]
fn optional_fresh_cases_match() -> Outcome<()> {
    if let Ok(path) = std::env::var("JD_RESPONSEHEADERS_CASES") {
        assert!(replay(&std::fs::read_to_string(path)?)? > 0);
    }
    Ok(())
}

#[test]
fn duplicates_keep_order_and_first_value() {
    let headers = ResponseHeaders::parse("Set-Cookie: a=1\nset-cookie:b=2\r\nX:  y ");
    assert_eq!(headers.get("SET-COOKIE"), Some("a=1"));
    assert_eq!(headers.all("set-cookie"), ["a=1", "b=2"]);
    assert_eq!(headers.get("x"), Some("y"));
    assert_eq!(headers.all("missing"), [] as [&str; 0]);
}
