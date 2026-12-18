use crate::redirect::Method;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Empty,
    Fixed(u64),
    UntilEof,
    Chunked,
}

#[must_use]
pub fn mode(method: Method, status: i32, length: Option<u64>, chunked: bool) -> Mode {
    if method == Method::Head {
        return Mode::Empty;
    }
    if chunked {
        return Mode::Chunked;
    }
    match length {
        Some(0) => Mode::Empty,
        Some(length) => Mode::Fixed(length),
        None if status == 204 => Mode::Empty,
        None => Mode::UntilEof,
    }
}
