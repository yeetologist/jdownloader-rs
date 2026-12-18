#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

pub const DEFAULT_ENCODING: &str = "application/x-www-form-urlencoded";

fn line_matches(value: &str, needle: &str) -> bool {
    !value.contains(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']) && value.contains(needle)
}

#[must_use]
pub fn settings(entries: &[(String, String)]) -> (Method, String) {
    let mut method = Method::Get;
    let mut encoding = DEFAULT_ENCODING.to_owned();
    for (key, value) in entries {
        if key.eq_ignore_ascii_case("enctype") {
            encoding.clone_from(value);
        } else if key.eq_ignore_ascii_case("method") {
            let lower = value.to_lowercase();
            method = if line_matches(&lower, "post") {
                Method::Post
            } else if line_matches(&lower, "get") {
                Method::Get
            } else {
                Method::Post
            };
        }
    }
    (method, encoding)
}
