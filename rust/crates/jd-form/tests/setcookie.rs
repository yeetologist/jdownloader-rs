use jd_form::setcookie::{Cookie, SameSite, parse};

type Expected = Option<(
    String,
    Option<String>,
    String,
    String,
    bool,
    bool,
    Option<String>,
)>;

fn check(line: &str) -> Result<(), Box<dyn std::error::Error>> {
    let (scheme, host, path, header, count, expected): (
        String,
        String,
        String,
        String,
        usize,
        Expected,
    ) = serde_json::from_str(line)?;
    let actual = parse(&host, &path, scheme == "https", &header).map(|cookie: Cookie| {
        let same_site = cookie.same_site.map(|site| {
            match site {
                SameSite::Lax => "Lax",
                SameSite::Strict => "Strict",
                SameSite::None => "None",
            }
            .to_owned()
        });
        (
            cookie.key,
            cookie.value,
            cookie.domain,
            cookie.path,
            cookie.host_only,
            cookie.secure,
            same_site,
        )
    });
    assert_eq!(usize::from(actual.is_some()), count, "count: {line}");
    assert_eq!(actual, expected, "cookie: {line}");
    Ok(())
}

#[test]
fn replay_java_set_cookie() {
    let fixed = include_str!("../../../fixtures/setcookie.jsonl");
    assert_eq!(fixed.lines().count(), 303);
    let fresh = std::env::var_os("JD_SETCOOKIE_CASES")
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
fn rejects_foreign_domain_and_insecure_secure() {
    assert_eq!(
        parse("www.a.invalid", "/", true, "k=v; Domain=b.invalid"),
        None
    );
    assert_eq!(parse("a.invalid", "/", false, "k=v; Secure"), None);
    let cookie = parse(
        "www.a.invalid",
        "/p/q",
        true,
        "k=v; Domain=.A.invalid; Secure",
    )
    .unwrap();
    assert_eq!(
        (cookie.domain.as_str(), cookie.path.as_str()),
        ("a.invalid", "/p")
    );
    assert!(cookie.secure && !cookie.host_only);
}

#[test]
fn parsed_cookie_scope() {
    let cookie = jd_form::setcookie::parse(
        "a.example.invalid",
        "/dir/page",
        true,
        "k=v; Domain=example.invalid; Secure",
    )
    .unwrap();
    assert!(cookie.matches("b.example.invalid", "/dir/next", true));
    assert!(!cookie.matches("b.example.invalid", "/dir/next", false));
    assert!(!cookie.matches("b.example.invalid", "/directory", true));
    assert!(!cookie.matches("notexample.invalid", "/dir", true));
}
