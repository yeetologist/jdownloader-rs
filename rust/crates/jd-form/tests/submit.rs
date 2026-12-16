use jd_form::InputField;
use jd_form::submit::{preferred_submit, set_preferred_submit, set_preferred_submit_value};
use serde_json::{Value, json};

type Spec = (Option<String>, Option<String>, String, bool);
type Case = (
    Vec<Spec>,
    Vec<(Option<String>, Option<String>, bool, bool)>,
    Value,
    Vec<Value>,
    Vec<Value>,
    Vec<(Option<String>, Value)>,
);

fn build(spec: &[Spec]) -> Vec<(InputField, bool)> {
    spec.iter()
        .map(|(key, value, kind, disabled)| {
            let submit = kind == "is" || kind == "bs";
            let value = if submit && value.is_none() {
                Some(String::new())
            } else {
                value.clone()
            };
            let field = InputField {
                key: key.clone(),
                value,
                disabled: *disabled || kind == "f",
            };
            (field, submit)
        })
        .collect()
}

fn check(line: &str) -> Result<(), serde_json::Error> {
    let (spec, fields, initial, pairs, toggles, named): Case = serde_json::from_str(line)?;
    let owned = build(&spec);
    let refs: Vec<_> = owned.iter().map(|(f, s)| (f, *s)).collect();
    let snap: Vec<_> = refs
        .iter()
        .map(|(f, s)| (f.key.clone(), f.value.clone(), *s, f.disabled))
        .collect();
    assert_eq!(snap, fields, "{line}");
    assert_eq!(json!(preferred_submit(&refs, None)), initial, "{line}");
    let n = refs.len();
    let choices: Vec<Option<usize>> = std::iter::once(None).chain((0..n).map(Some)).collect();
    let mut expected = pairs.iter();
    for a in &choices {
        for b in &choices {
            let state = set_preferred_submit(&refs, set_preferred_submit(&refs, None, *a), *b);
            assert_eq!(
                Some(&json!(preferred_submit(&refs, state))),
                expected.next(),
                "{line} {a:?} {b:?}"
            );
        }
    }
    for (index, toggle) in toggles.iter().enumerate() {
        let state = set_preferred_submit(&refs, None, Some(index));
        let mut copy = owned.clone();
        copy[index].0.disabled = !copy[index].0.disabled;
        let flipped: Vec<_> = copy.iter().map(|(f, s)| (f, *s)).collect();
        let restored = json!([
            preferred_submit(&flipped, state),
            preferred_submit(&refs, state)
        ]);
        assert_eq!(&restored, toggle, "{line} toggle {index}");
    }
    for (query, result) in &named {
        let got = match set_preferred_submit_value(&refs, query.as_deref()) {
            Ok(state) => json!([preferred_submit(&refs, state)]),
            Err(_) => json!("missing"),
        };
        assert_eq!(&got, result, "{line} query {query:?}");
    }
    Ok(())
}

#[test]
fn replay_java_preferred_submit() {
    let fixed = include_str!("../../../fixtures/submit.jsonl");
    assert_eq!(fixed.lines().count(), 269);
    let fresh = std::env::var_os("JD_SUBMIT_CASES")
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
