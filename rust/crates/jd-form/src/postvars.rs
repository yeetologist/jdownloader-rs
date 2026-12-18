use crate::FormPart;

#[must_use]
pub fn body(parts: &[FormPart]) -> String {
    let mut buffer = String::new();
    for part in parts {
        if let FormPart::Variable { key, value } = part {
            buffer.push('&');
            buffer.push_str(key);
            buffer.push('=');
            buffer.push_str(value.as_deref().unwrap_or_default());
        }
    }
    buffer.split_off(buffer.len().min(1))
}
