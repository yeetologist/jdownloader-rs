use crate::ParsedField;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePart {
    pub key: String,
    pub filename: String,
    pub path: String,
}

#[must_use]
pub fn file_part(field: &ParsedField) -> Option<FilePart> {
    if !field.element_type.is_file() || field.field.disabled {
        return None;
    }
    let key = field.field.key.clone()?;
    let path = normalize(field.field.value.as_deref()?);
    let filename = path.rsplit('/').next().unwrap_or_default().to_owned();
    Some(FilePart {
        key,
        filename,
        path,
    })
}

fn normalize(value: &str) -> String {
    let mut path = String::with_capacity(value.len());
    for c in value.chars() {
        if !(c == '/' && path.ends_with('/')) {
            path.push(c);
        }
    }
    if path.len() > 1 && path.ends_with('/') {
        path.pop();
    }
    path
}
