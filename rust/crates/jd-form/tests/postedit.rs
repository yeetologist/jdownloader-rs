use jd_form::postedit::Variables;

type Entry = (Option<String>, Option<String>);
type Pair = Option<Entry>;
type Op = (String, Option<String>, Option<String>);

fn check(line: &str) -> Result<(), Box<dyn std::error::Error>> {
    let (ops, results, entries): (Vec<Op>, Vec<Option<serde_json::Value>>, Vec<Entry>) =
        serde_json::from_str(line)?;
    let mut variables = Variables::default();
    let mut actual = Vec::new();
    for (name, key, value) in &ops {
        let result = match name.as_str() {
            "add" => {
                variables.add(key.as_deref(), value.as_deref());
                None
            }
            "put" => {
                variables.put(key.as_deref(), value.as_deref());
                None
            }
            _ => {
                let found: Pair = variables
                    .lookup(key.as_deref())
                    .map(|(k, v)| (k.map(str::to_owned), v.map(str::to_owned)));
                found.map(serde_json::to_value).transpose()?
            }
        };
        actual.push(result);
    }
    assert_eq!(actual, results, "results: {line}");
    assert_eq!(variables.entries(), entries.as_slice(), "entries: {line}");
    Ok(())
}

#[test]
fn replay_java_post_variables() {
    let fixed = include_str!("../../../fixtures/postedit.jsonl");
    assert_eq!(fixed.lines().count(), 1356);
    let fresh = std::env::var_os("JD_POSTEDIT_CASES")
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
fn put_replaces_first_case_insensitive_match_only() {
    let mut variables = Variables::default();
    variables.add(Some("Key"), Some("1"));
    variables.add(Some("key"), Some("2"));
    variables.add(None, None);
    variables.put(Some("KEY"), Some(" 3 "));
    variables.put(None, Some("4"));
    assert_eq!(
        variables.lookup(Some("kEy")),
        Some((Some("KEY"), Some(" 3 ")))
    );
    assert_eq!(variables.lookup(None), None);
    assert_eq!(variables.entries().len(), 4);
}
