use jd_form::redirect::{Method, from_location};
#[test]
fn relative_post_redirects() {
    let fresh = std::env::var_os("JD_RELATIVE_CASES")
        .map(std::fs::read_to_string)
        .transpose()
        .unwrap()
        .unwrap_or_default();
    for line in include_str!("../../../fixtures/relative.jsonl")
        .lines()
        .chain(fresh.lines())
    {
        let (code, verb, location, next, target, error): (
            i32,
            String,
            String,
            String,
            String,
            Option<String>,
        ) = serde_json::from_str(line).unwrap();
        assert_eq!(verb, "POST");
        assert_eq!(error, None);
        let (method, url) = from_location(
            code,
            Method::Post,
            "https://base.invalid/dir/page?x=1",
            Some(&location),
        )
        .unwrap()
        .unwrap();
        assert_eq!(url, target, "{line}");
        assert_eq!(format!("{method:?}").to_uppercase(), next);
    }
}
