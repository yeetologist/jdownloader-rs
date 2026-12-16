use jd_form::headers::Headers;
use serde_json::Value;

fn snapshot(headers: &Headers) -> Value {
    headers
        .iter()
        .map(|(key, value)| Value::from(vec![key, value]))
        .collect()
}

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

fn apply(headers: &mut Headers, op: &[String]) -> Outcome<Value> {
    let (key, value) = (op[1].as_str(), op[2].as_str());
    Ok(match op[0].as_str() {
        "put" => {
            headers.put(key, value);
            Value::Null
        }
        "get" => headers.get(key).map_or(Value::Null, Value::from),
        "contains" => Value::from(headers.contains(key)),
        "remove" => headers
            .remove(key)
            .map_or(Value::Null, |(k, v)| Value::from(vec![k, v])),
        "clear" => {
            headers.clear();
            Value::Null
        }
        "clone" => {
            let mut copy = headers.clone();
            copy.put("X-Clone", "1");
            if copy.len() > 1 {
                let first = copy.iter().next().map(|(k, _)| k.to_owned());
                copy.remove(&first.unwrap_or_default());
            }
            snapshot(&copy)
        }
        other => return Err(format!("unknown operation {other}").into()),
    })
}

fn check(line: &str) -> Outcome<()> {
    let (ops, expected): (Vec<Vec<String>>, Vec<Value>) = serde_json::from_str(line)?;
    assert_eq!(ops.len(), expected.len(), "{line}");
    let mut headers = Headers::default();
    for (op, want) in ops.iter().zip(expected) {
        let result = apply(&mut headers, op)?;
        let got = Value::from(vec![result, Value::from(headers.len()), snapshot(&headers)]);
        assert_eq!(got, want, "{op:?} in {line}");
    }
    Ok(())
}

#[test]
fn replay_java_request_headers() {
    let fixed = include_str!("../../../fixtures/headers.jsonl");
    assert_eq!(fixed.lines().count(), 265);
    let fresh = std::env::var_os("JD_HEADERS_CASES")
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
fn replaces_in_place_and_clones_independently() {
    let mut headers = Headers::default();
    headers.put("Accept", "a");
    headers.put("X-Synthetic", "b");
    headers.put("ACCEPT", "c");
    let copy = headers.clone();
    assert_eq!(
        headers.remove("accept"),
        Some(("ACCEPT".into(), "c".into()))
    );
    assert_eq!(
        copy.iter().collect::<Vec<_>>(),
        [("ACCEPT", "c"), ("X-Synthetic", "b")]
    );
    assert_eq!(headers.get("Accept"), None);
    assert!(headers.contains("x-synthetic"));
}
