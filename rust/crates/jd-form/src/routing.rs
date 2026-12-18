use crate::method::Method;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Get,
    Post,
    Multipart,
}

#[must_use]
pub fn route(method: Method, encoding: Option<&str>) -> Route {
    match (method, encoding) {
        (Method::Get, _) => Route::Get,
        (Method::Post, Some(value)) if value.to_lowercase().ends_with("form-data") => {
            Route::Multipart
        }
        (Method::Post, _) => Route::Post,
    }
}
