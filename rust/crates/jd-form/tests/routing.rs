use jd_form::method::Method;
use jd_form::routing::{Route, route};

type Case = (String, Option<String>, String);

fn check(line: &str) -> Result<(), serde_json::Error> {
    let (method, encoding, expected): Case = serde_json::from_str(line)?;
    assert!(method == "GET" || method == "POST", "{line}");
    let method = if method == "GET" {
        Method::Get
    } else {
        Method::Post
    };
    let name = match route(method, encoding.as_deref()) {
        Route::Get => "Get",
        Route::Post => "Post",
        Route::Multipart => "Multipart",
    };
    assert_eq!(name, expected, "{line}");
    Ok(())
}

#[test]
fn replay_java_form_request_routing() {
    let fixed = include_str!("../../../fixtures/routing.jsonl");
    assert_eq!(fixed.lines().count(), 62);
    let fresh = std::env::var_os("JD_ROUTING_CASES")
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
