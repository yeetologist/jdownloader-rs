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

pub fn from_location(
    status: i32,
    method: Method,
    base: &str,
    location: Option<&str>,
) -> Result<Option<(Method, String)>, Error> {
    let location = location
        .filter(|_| matches!(status, 201 | 301..=303 | 305 | 307 | 308))
        .ok_or(Error::InvalidLocation)?;
    let url = destination(location).or_else(|_| crate::action::locate(base, location))?;
    let url = destination(&url)?;
    let status = u16::try_from(status).map_err(|_| Error::InvalidLocation)?;
    Ok(transition(status, method).map(|next| (next, url)))
}
