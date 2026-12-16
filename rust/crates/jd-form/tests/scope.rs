use jd_form::scope::{is_cookie_path_match, matches};
use serde_json::Value;

type Case = (String, bool, String, bool, String, String, bool, Value);

fn url_path(file: &str) -> &str {
    let file = file.split('#').next().unwrap_or_default();
    file.rsplit_once('?').map_or(file, |(path, _)| path)
}

fn check(line: &str) -> Result<(), serde_json::Error> {
    let (domain, host_only, cookie_path, secure, host, file, https, expected): Case =
        serde_json::from_str(line)?;
    let path = url_path(&file);
    let actual = Value::from(vec![
        matches(&domain, host_only, &cookie_path, secure, &host, path, https),
        is_cookie_path_match(&cookie_path, path),
    ]);
    assert_eq!(actual, expected, "{line}");
    Ok(())
}

#[test]
fn replay_java_cookie_scope() {
    let fixed = include_str!("../../../fixtures/scope.jsonl");
    assert_eq!(fixed.lines().count(), 759);
    let fresh = std::env::var_os("JD_SCOPE_CASES")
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
fn applies_suffix_host_only_path_and_secure_rules() {
    assert!(matches(
        ".Example.invalid",
        false,
        "/a",
        false,
        "SUB.example.invalid",
        "/a/b",
        false
    ));
    assert!(!matches(
        "example.invalid",
        false,
        "/",
        false,
        "xexample.invalid",
        "/",
        false
    ));
    assert!(!matches(
        "example.invalid",
        true,
        "/",
        false,
        "sub.example.invalid",
        "/",
        false
    ));
    assert!(!matches(
        "example.invalid",
        false,
        "/",
        true,
        "example.invalid",
        "/",
        false
    ));
    assert!(!is_cookie_path_match("/a", "/ab"));
    assert!(is_cookie_path_match("/a/", "/a/b"));
}
