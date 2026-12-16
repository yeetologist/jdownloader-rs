use jd_form::action::resolve;
use jd_form::redirect::{Method, destination, transition};

const BASE: &str = "https://base.invalid/dir/page?x=1";

type Case = (
    i32,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn method(name: &str) -> Option<Method> {
    match name {
        "GET" => Some(Method::Get),
        "POST" => Some(Method::Post),
        "HEAD" => Some(Method::Head),
        _ => None,
    }
}

fn name(method: Method) -> &'static str {
    match method {
        Method::Get => "GET",
        Method::Post => "POST",
        Method::Head => "HEAD",
    }
}

fn check(line: &str) -> Result<(), Box<dyn std::error::Error>> {
    let (code, verb, location, result, url, error): Case = serde_json::from_str(line)?;
    let headered = matches!(code, 201 | 301 | 302 | 303 | 305 | 307 | 308);
    let location = location.filter(|_| headered);
    let target = location.and_then(|location| {
        if location.is_empty() {
            resolve(Some(BASE), Some("")).ok().flatten()
        } else {
            destination(&location).ok()
        }
    });
    let actual = match target {
        None => (None, None, Some("IllegalStateException".to_owned())),
        Some(target) => {
            match transition(u16::try_from(code)?, method(&verb).ok_or("unknown method")?) {
                None => (None, None, None),
                Some(next) => (Some(name(next).to_owned()), Some(target), None),
            }
        }
    };
    assert_eq!(actual, (result, url, error), "{line}");
    Ok(())
}

#[test]
fn replay_java_redirect_transitions() {
    let fixed = include_str!("../../../fixtures/redirect.jsonl");
    assert_eq!(fixed.lines().count(), 1323);
    let fresh = std::env::var_os("JD_REDIRECT_CASES")
        .map(std::fs::read_to_string)
        .transpose()
        .unwrap();
    for line in fixed
        .lines()
        .chain(fresh.as_deref().unwrap_or_default().lines())
    {
        check(line).unwrap();
    }
}

#[test]
fn unsupported_statuses_have_no_transition() {
    for status in [0, 100, 202, 204, 300, 304, 305, 306, 309, 404, 500] {
        for verb in [Method::Get, Method::Post, Method::Head] {
            assert_eq!(transition(status, verb), None);
        }
    }
}
