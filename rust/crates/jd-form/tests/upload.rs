use jd_form::FieldParser;
use jd_form::upload::{FilePart, file_part};

type Case = (
    String,
    bool,
    bool,
    Option<String>,
    Vec<(String, String, String)>,
);

#[test]
fn replay_java_uploads() {
    let parser = FieldParser::new().unwrap();
    let fixed = include_str!("../../../fixtures/upload.jsonl");
    assert_eq!(fixed.lines().count(), 273);
    let fresh = std::env::var_os("JD_UPLOAD_CASES")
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
        let (html, enable, set, path, expected): Case = serde_json::from_str(line).unwrap();
        let mut parsed = parser.parse_detailed_field(&html);
        if enable {
            parsed.field.disabled = false;
        }
        if set && parsed.element_type.is_file() {
            parsed.field.value = path;
        }
        let expected: Vec<_> = expected
            .into_iter()
            .map(|(key, filename, path)| FilePart {
                key,
                filename,
                path,
            })
            .collect();
        let actual: Vec<_> = file_part(&parsed).into_iter().collect();
        assert_eq!(actual, expected, "{line}");
    }
}
