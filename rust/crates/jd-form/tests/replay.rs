use jd_form::{Form, InputField};
use serde_json::{Value, json};

type Input = (Option<String>, Option<String>, bool, i32);
type Scenario = (
    Vec<Input>,
    Option<String>,
    String,
    Option<String>,
    Value,
    Value,
);

fn snapshot(form: &Form, query: Option<&str>, name: &str) -> Result<Value, jd_distance::Error> {
    let fields: Vec<_> = form
        .fields()
        .iter()
        .map(|f| (&f.key, &f.value, f.disabled))
        .collect();
    let index = form.index_by_name(name);
    Ok(json!([
        fields,
        form.best_variable(query)?,
        index.map_or_else(|| json!(-1), |i| json!(i)),
        index.is_some(),
        form.property_string(),
        form.vars_map()
    ]))
}

#[test]
fn replay_java_forms() {
    let fresh = std::env::var_os("JD_FRESH_FORMS")
        .map(std::fs::read_to_string)
        .transpose()
        .unwrap();
    let cases = fresh
        .as_deref()
        .unwrap_or(include_str!("../../../fixtures/forms.jsonl"));
    assert_eq!(cases.lines().count(), 256);
    for (n, line) in cases.lines().enumerate() {
        let (inputs, query, name, value, before, after): Scenario =
            serde_json::from_str(line).unwrap();
        let mut form = Form::default();
        for (key, value, disabled, index) in inputs {
            form.insert(
                InputField {
                    key,
                    value,
                    disabled,
                },
                index,
            );
        }
        assert_eq!(
            snapshot(&form, query.as_deref(), &name).unwrap(),
            before,
            "before put, case {n}"
        );
        form.put(&name, value.as_deref());
        assert_eq!(
            snapshot(&form, query.as_deref(), &name).unwrap(),
            after,
            "after put, case {n}"
        );
    }
}
