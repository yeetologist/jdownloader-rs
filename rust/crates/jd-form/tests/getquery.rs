use jd_form::action::Error;
use jd_form::getquery::merge;

type Case = (String, String, Option<String>, Option<String>);

#[test]
fn replay_java_get_queries() {
    let fixed = include_str!("../../../fixtures/getquery.jsonl");
    assert_eq!(fixed.lines().count(), 480);
    let fresh = std::env::var_os("JD_GETQUERY_CASES")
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
        let (action, properties, expected, error): Case = serde_json::from_str(line).unwrap();
        assert_eq!(
            merge(&action, &properties),
            match error.as_deref() {
                Some("MalformedURLException") => Err(Error::MalformedBase),
                Some("WTFException") => Err(Error::InvalidLocation),
                None => Ok(expected.unwrap()),
                Some(other) => panic!("unexpected Java failure: {other}"),
            },
            "{line}"
        );
    }
}
