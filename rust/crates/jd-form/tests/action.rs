use jd_form::action::{Error, resolve};

type Case = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

#[test]
fn replay_java_actions() {
    let fixed = include_str!("../../../fixtures/action.jsonl");
    assert_eq!(fixed.lines().count(), 559);
    let fresh = std::env::var_os("JD_ACTION_CASES")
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
        let (base, action, expected, error): Case = serde_json::from_str(line).unwrap();
        assert_eq!(
            resolve(base.as_deref(), action.as_deref()),
            match error.as_deref() {
                Some("MalformedURLException") => Err(Error::MalformedBase),
                Some("WTFException") => Err(Error::InvalidLocation),
                None => Ok(expected),
                Some(other) => panic!("unexpected Java failure: {other}"),
            },
            "{line}"
        );
    }
}
