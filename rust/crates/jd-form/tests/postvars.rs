use jd_form::{FormPart, postvars::body, upload::FilePart};

type Case = (Vec<Vec<Option<String>>>, Option<String>);

fn part(raw: &[Option<String>]) -> Option<FormPart> {
    let text = |index: usize| raw.get(index).cloned().flatten();
    Some(if text(0)? == "var" {
        FormPart::Variable {
            key: text(1)?,
            value: raw[2].clone(),
        }
    } else {
        FormPart::File(FilePart {
            key: text(1)?,
            filename: text(2)?,
            path: text(3)?,
        })
    })
}

#[test]
fn postvars_match_java_post_data_string() {
    let recorded = include_str!("../../../fixtures/postvars.jsonl");
    let fresh = std::env::var_os("JD_POSTVARS_CASES")
        .map(std::fs::read_to_string)
        .transpose()
        .unwrap();
    for cases in std::iter::once(recorded).chain(fresh.as_deref()) {
        assert_eq!(cases.lines().count(), 256);
        for line in cases.lines() {
            let (raw, expected): Case = serde_json::from_str(line).unwrap();
            let parts: Vec<_> = raw.iter().map(|p| part(p).unwrap()).collect();
            let has_variables = parts.iter().any(|p| matches!(p, FormPart::Variable { .. }));
            let actual = body(&parts);
            assert_eq!(has_variables.then_some(actual.clone()), expected, "{line}");
            if !has_variables {
                assert_eq!(actual, "", "{line}");
            }
        }
    }
}
