use crate::action::{Error, request_url};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Head,
}

#[must_use]
pub fn transition(status: u16, method: Method) -> Option<Method> {
    match (status, method) {
        (200 | 201 | 301 | 302 | 303, Method::Head) => Some(Method::Head),
        (200 | 201 | 301..=303, Method::Get | Method::Post) => Some(Method::Get),
        (307 | 308, _) => Some(method),
        _ => None,
    }
}

pub fn destination(location: &str) -> Result<String, Error> {
    request_url(location)
}
