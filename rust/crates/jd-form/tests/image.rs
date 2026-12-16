use jd_form::{FieldParser, image::coordinates};

type Case = (String, Vec<(bool, Vec<(String, Option<String>)>)>);

fn check(parser: &FieldParser, line: &str) -> Result<(), serde_json::Error> {
    let (html, results): Case = serde_json::from_str(line)?;
    let fields = parser.parse_detailed_fields(&html);
    assert_eq!(fields.len(), results.len(), "{html}");
    for (index, (image, expected)) in results.iter().enumerate() {
        let got: Vec<_> = coordinates(&fields, index)
            .into_iter()
            .map(|(key, value)| (key, Some(value)))
            .collect();
        if *image {
            assert_eq!(&got, expected, "{html} {index}");
        } else {
            assert!(got.is_empty(), "{html} {index}");
        }
    }
    assert!(coordinates(&fields, results.len()).is_empty(), "{html}");
    Ok(())
}

#[test]
fn replay_java_image_coordinates() {
    let parser = FieldParser::new().unwrap();
    let fixed = include_str!("../../../fixtures/image.jsonl");
    assert_eq!(fixed.lines().count(), 507);
    let fresh = std::env::var_os("JD_IMAGE_CASES")
        .map(std::fs::read_to_string)
        .transpose()
        .unwrap();
    for line in fixed
        .lines()
        .chain(fresh.as_deref().unwrap_or_default().lines())
    {
        check(&parser, line).unwrap();
    }
}
