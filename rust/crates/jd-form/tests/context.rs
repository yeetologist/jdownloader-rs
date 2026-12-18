use jd_form::action;
use jd_form::context::{Error, target};

type Case = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

#[test]
fn replay_java_form_request_targets() {
    let fixed = include_str!("../../../fixtures/context.jsonl");
    assert_eq!(fixed.lines().count(), 1190);
    let fresh = std::env::var_os("JD_CONTEXT_CASES")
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
        let (current, action, _page, expected, error): Case = serde_json::from_str(line).unwrap();
        assert_eq!(
            target(current.as_deref(), action.as_deref()),
            match error.as_deref() {
                Some("MalformedURLException") => Err(Error::Action(action::Error::MalformedBase)),
                Some("WTFException") => Err(Error::Action(action::Error::InvalidLocation)),
                Some("NullPointerException:no valid action url") => Err(Error::NoValidAction),
                None => Ok(expected.unwrap()),
                Some(other) => panic!("unexpected Java failure: {other}"),
            },
            "{line}"
        );
    }
}
