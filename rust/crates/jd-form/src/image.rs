use crate::{ElementType, ParsedField};

#[must_use]
pub fn coordinates(fields: &[ParsedField], index: usize) -> Vec<(String, String)> {
    let Some(entry) = fields.get(index) else {
        return Vec::new();
    };
    if entry.field.disabled || entry.element_type != ElementType::Input("IMAGE") {
        return Vec::new();
    }
    let Some(key) = entry.field.key.as_deref() else {
        return Vec::new();
    };
    ["x", "y"]
        .into_iter()
        .filter_map(|axis| {
            let name = format!("{key}.{axis}");
            let taken = fields.iter().any(|other| {
                other
                    .field
                    .key
                    .as_deref()
                    .unwrap_or_default()
                    .eq_ignore_ascii_case(&name)
            });
            let value = entry.property(axis)?;
            (!taken).then(|| (name, value.to_owned()))
        })
        .collect()
}
