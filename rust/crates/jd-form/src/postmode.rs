#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Variables,
    String,
    Bytes,
    Nothing,
}

#[must_use]
pub fn mode(variables: Option<usize>, text: Option<&str>, bytes: Option<&[u8]>) -> (Mode, usize) {
    if let Some(length) = variables {
        return (Mode::Variables, length);
    }
    if let Some(text) = text.filter(|text| !text.chars().all(|c| c <= ' ')) {
        return (Mode::String, text.len());
    }
    match bytes {
        Some(bytes) => (Mode::Bytes, bytes.len()),
        None => (Mode::Nothing, 0),
    }
}
