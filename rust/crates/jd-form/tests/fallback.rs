use jd_form::fallback::{Error, resolve};

type Case = (Option<String>, String, Option<String>, Option<String>);

#[test]
fn replay_java_fallback() {
    let fixed = include_str!("../../../fixtures/fallback.jsonl");
    assert_eq!(fixed.lines().count(), 918);
    let fresh = std::env::var_os("JD_FALLBACK_CASES")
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
        let (current, location, expected, error): Case = serde_json::from_str(line).unwrap();
        assert_eq!(
            resolve(current.as_deref(), &location),
            match error.as_deref() {
                Some("CurrentMalformedURLException") => Err(Error::MalformedCurrent),
                Some("IOException") => Err(Error::NoRequest),
                Some("WTFException") => Err(Error::InvalidLocation),
                Some("MalformedURLException") => Err(Error::MalformedUrl),
                None => Ok(expected.unwrap()),
                Some(other) => panic!("unexpected Java failure: {other}"),
            },
            "{line}"
        );
    }
}
