use jd_form::jar::Jar;
use jd_form::setcookie::{Cookie, SameSite};
use serde_json::Value;

type Described = (
    String,
    Option<String>,
    String,
    String,
    bool,
    bool,
    Option<String>,
);

fn site(text: Option<&str>) -> Option<SameSite> {
    match text {
        Some("Lax") => Some(SameSite::Lax),
        Some("Strict") => Some(SameSite::Strict),
        Some("None") => Some(SameSite::None),
        _ => None,
    }
}

fn describe(cookie: &Cookie) -> Described {
    let same_site = cookie.same_site.map(|value| {
        match value {
            SameSite::Lax => "Lax",
            SameSite::Strict => "Strict",
            SameSite::None => "None",
        }
        .to_owned()
    });
    (
        cookie.key.clone(),
        cookie.value.clone(),
        cookie.domain.clone(),
        cookie.path.clone(),
        cookie.host_only,
        cookie.secure,
        same_site,
    )
}

fn apply(jar: &mut Jar, op: &[Value]) -> Result<(), Box<dyn std::error::Error>> {
    match op.first().and_then(Value::as_str) {
        Some("add") => {
            let (key, value, domain, path, host_only, secure, same_site): Described =
                serde_json::from_value(op[1].clone())?;
            jar.add(Cookie {
                key,
                value,
                domain,
                path,
                host_only,
                secure,
                same_site: site(same_site.as_deref()),
            });
        }
        Some("remove") => {
            let key = op[1].as_str().ok_or("key")?;
            assert_eq!(Some(jar.remove(key)), op[2].as_bool(), "remove {key}");
        }
        Some("clear") => jar.clear(),
        other => return Err(format!("unknown {other:?}").into()),
    }
    Ok(())
}

fn check(line: &str) -> Result<(), Box<dyn std::error::Error>> {
    let (ops, expected): (Vec<Vec<Value>>, Vec<Described>) = serde_json::from_str(line)?;
    let mut jar = Jar::default();
    for op in &ops {
        apply(&mut jar, op)?;
    }
    let actual: Vec<Described> = jar.cookies().iter().map(describe).collect();
    assert_eq!(actual, expected, "{line}");
    Ok(())
}

#[test]
fn replay_java_cookie_jar() {
    let fixed = include_str!("../../../fixtures/jar.jsonl");
    assert_eq!(fixed.lines().count(), 278);
    let fresh = std::env::var_os("JD_JAR_CASES")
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
fn replaces_in_place_and_keeps_secure() {
    let cookie = |key: &str, value: &str, secure| Cookie {
        key: key.to_owned(),
        value: Some(value.to_owned()),
        domain: "a.invalid".to_owned(),
        path: "/".to_owned(),
        host_only: true,
        secure,
        same_site: None,
    };
    let mut jar = Jar::default();
    jar.add(cookie("a", "1", true));
    jar.add(cookie("b", "1", false));
    jar.add(cookie("a", "2", false));
    jar.add(cookie("b", "2", false));
    let values: Vec<_> = jar.cookies().iter().map(|c| c.value.as_deref()).collect();
    assert_eq!(values, [Some("1"), Some("2")]);
    assert!(jar.remove("A"));
    assert!(!jar.remove("a"));
    jar.clear();
    assert_eq!(jar.cookies(), []);
}
