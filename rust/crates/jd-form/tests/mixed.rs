use jd_form::{
    DocumentParser,
    plan::{Attachment, Error},
};
fn bytes(hex: &str) -> Result<Vec<u8>, std::num::ParseIntError> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
        .collect()
}
#[test]
fn mixed_forms() {
    let parser = DocumentParser::new().unwrap();
    let fresh = std::env::var_os("JD_MIXED_CASES")
        .map(std::fs::read_to_string)
        .transpose()
        .unwrap()
        .unwrap_or_default();
    for line in include_str!("../../../fixtures/mixed.jsonl")
        .lines()
        .chain(fresh.lines())
    {
        let [html, name, data, ty, len, expected]: [String; 6] =
            serde_json::from_str(line).unwrap();
        let mut form = parser.parse(html).unwrap();
        form.fields[1].field.disabled = false;
        form.fields[1].field.value = Some(name.clone());
        let files = [Attachment {
            key: "f",
            filename: &name,
            data: &bytes(&data).unwrap(),
        }];
        let plan = form.multipart(None, None, "--jd-test", &files).unwrap();
        assert_eq!(plan.body, bytes(&expected).unwrap());
        assert_eq!(plan.headers.get("Content-Type"), Some(ty.as_str()));
        assert_eq!(plan.headers.get("Content-Length"), Some(len.as_str()));
    }
}
#[test]
fn rejects_ambiguous_parts() {
    let mut form=DocumentParser::new().unwrap().parse("<form action='https://example.invalid/' method=post enctype=multipart/form-data><input type=file name=f></form>".to_owned()).unwrap();
    form.fields[0].field.disabled = false;
    form.fields[0].field.value = Some("x".to_owned());
    let files = [Attachment {
        key: "f",
        filename: "x",
        data: b"--test",
    }];
    assert!(matches!(
        form.multipart(None, None, "--test", &files),
        Err(Error::Collision(_))
    ));
    assert!(form.multipart(None, None, "--good", &[]).is_err());
    form.fields[0].field.value = Some("y".to_owned());
    assert!(form.multipart(None, None, "--good", &files).is_err());
    form.fields[0].field.disabled = true;
    assert!(form.multipart(None, None, "--good", &files).is_err());
}
