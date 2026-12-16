use jd_form::expiry::{cookie_expiry, expires};

const NOW: i64 = 1_781_568_000_123;

fn check(line: &str) -> Result<(), Box<dyn std::error::Error>> {
    let (header, count, expected): (String, usize, Option<(String, i64)>) =
        serde_json::from_str(line)?;
    let actual = cookie_expiry(&header, NOW);
    assert_eq!(usize::from(actual.is_some()), count, "count: {line}");
    let want = expected.and_then(|(kind, value)| match kind.as_str() {
        "none" => None,
        "max-age" => Some(NOW + value),
        _ => Some(value),
    });
    assert_eq!(actual.flatten(), want, "expiry: {line}");
    assert_eq!(expires(&header, NOW), want, "expires: {line}");
    Ok(())
}

#[test]
fn replay_java_cookie_expiry() -> Result<(), Box<dyn std::error::Error>> {
    let fixed = include_str!("../../../fixtures/expiry.jsonl");
    assert_eq!(fixed.lines().count(), 298);
    fixed.lines().try_for_each(check)?;
    if let Some(path) = std::env::var_os("JD_EXPIRY_CASES") {
        let fresh = std::fs::read_to_string(path)?;
        assert_eq!(fresh.lines().count(), 256);
        fresh.lines().try_for_each(check)?;
    }
    Ok(())
}
