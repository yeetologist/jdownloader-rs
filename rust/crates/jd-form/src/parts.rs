use crate::{ElementType, ParsedField, image, payload, upload};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormPart {
    Variable { key: String, value: Option<String> },
    File(upload::FilePart),
}

#[must_use]
pub fn form_data(fields: &[ParsedField], preferred: Option<usize>) -> Vec<FormPart> {
    let mut parts = Vec::new();
    for index in payload::included_indices(fields, preferred) {
        let parsed = &fields[index];
        match parsed.element_type {
            ElementType::Input("IMAGE") => {
                for (key, value) in image::coordinates(fields, index) {
                    parts.push(FormPart::Variable {
                        key,
                        value: Some(value),
                    });
                }
            }
            ElementType::Input("FILE") => {
                if let Some(file) = upload::file_part(parsed) {
                    parts.push(FormPart::File(file));
                }
            }
            _ => {
                if let Some(key) = &parsed.field.key {
                    parts.push(FormPart::Variable {
                        key: key.clone(),
                        value: parsed.field.value.clone(),
                    });
                }
            }
        }
    }
    parts
}
