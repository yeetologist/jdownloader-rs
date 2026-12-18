#[must_use]
pub fn write(boundary: &str, key: &str, filename: &str, mime: &str, data: &[u8]) -> Vec<u8> {
    let header = format!(
        "{boundary}\r\nContent-Disposition: form-data; name=\"{key}\"; filename=\"{filename}\"\r\nContent-Type: {mime}\r\nContent-Length: {}\r\n\r\n",
        data.len()
    );
    let mut output = Vec::with_capacity(header.len() + data.len() + 2);
    output.extend_from_slice(header.as_bytes());
    output.extend_from_slice(data);
    output.extend_from_slice(b"\r\n");
    output
}
