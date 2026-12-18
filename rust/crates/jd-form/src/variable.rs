#[must_use]
pub fn write(boundary: &str, key: &str, value: Option<&str>) -> Vec<u8> {
    format!(
        "{boundary}\r\nContent-Disposition: form-data; name=\"{key}\"\r\n\r\n{}\r\n",
        value.unwrap_or_default()
    )
    .into_bytes()
}
