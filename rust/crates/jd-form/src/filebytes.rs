#[must_use]
pub fn write(boundary: &str, key: &str, filename: &str, mime: &str, data: &[u8]) -> Vec<u8> {
    crate::binary::write(boundary, key, filename, mime, data)
}
