use jd_form::{DocumentParser, method::Method, plan::Error};
use serde_json::{Value, json};

#[test]
fn java_form_requests() {
    let parser = DocumentParser::new().unwrap();
    let fresh = std::env::var_os("JD_PLAN_CASES")
        .map(std::fs::read_to_string)
        .transpose()
        .unwrap();
    let recorded = include_str!("../../../fixtures/plan.jsonl");
    assert_eq!(recorded.lines().count(), 120);
    if let Some(lines) = &fresh {
        assert_eq!(lines.lines().count(), 256);
    }
    for line in recorded
        .lines()
        .chain(fresh.as_deref().unwrap_or_default().lines())
    {
        let case: Vec<Value> = serde_json::from_str(line).unwrap();
        let form = parser.forms(case[1].as_str().unwrap()).unwrap().remove(0);
        let plan = form.plan(case[0].as_str(), None, "--jd-test").unwrap();
        let method = match plan.method {
            Method::Get => "GET",
            Method::Post => "POST",
        };
        let actual = json!([
            method,
            plan.url,
            plan.headers.get("Content-Type"),
            plan.headers.get("Content-Length"),
            String::from_utf8(plan.body).unwrap()
        ]);
        assert_eq!(actual, json!(&case[2..]), "{line}");
    }
}

#[test]
fn refuses_implicit_file_reads() {
    let html = concat!(
        "<form action='/save' method=post enctype=multipart/form-data>",
        "<input type=file name=f></form>"
    );
    let mut form = DocumentParser::new()
        .unwrap()
        .parse(html.to_owned())
        .unwrap();
    assert!(form.fields[0].field.disabled);
    form.fields[0].field.disabled = false;
    form.fields[0].field.value = Some("synthetic".to_owned());
    assert!(matches!(
        form.plan(Some("https://example.invalid/"), None, "--jd-test"),
        Err(Error::FileUnsupported)
    ));
}
