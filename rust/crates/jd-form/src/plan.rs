use crate::{
    FormPart, ParsedForm, action, boundary, context, form_data, getquery,
    headers::Headers,
    method::Method,
    postvars,
    routing::{self, Route},
    variable,
};

#[derive(Debug)]
pub struct Plan {
    pub method: Method,
    pub url: String,
    pub headers: Headers,
    pub body: Vec<u8>,
}

#[derive(Debug)]
pub enum Error {
    Context(context::Error),
    Url(action::Error),
    Boundary(boundary::Error),
    FileUnsupported,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Context(error) => error.fmt(f),
            Self::Url(error) => error.fmt(f),
            Self::Boundary(error) => error.fmt(f),
            Self::FileUnsupported => f.write_str("multipart files require explicit content"),
        }
    }
}

impl std::error::Error for Error {}

impl ParsedForm {
    pub fn plan(
        &self,
        current: Option<&str>,
        preferred: Option<usize>,
        boundary: &str,
    ) -> Result<Plan, Error> {
        let target = context::target(current, self.action.as_deref()).map_err(Error::Context)?;
        let mut headers = Headers::default();
        let mut body = Vec::new();
        let url = match routing::route(self.method, Some(&self.encoding)) {
            Route::Get => {
                let properties = crate::properties(self.fields.iter().map(|field| &field.field));
                getquery::merge(&target, &properties).map_err(Error::Url)?
            }
            Route::Post => {
                body = postvars::body(&form_data(&self.fields, preferred)).into_bytes();
                headers.put("Content-Type", &self.encoding);
                target
            }
            Route::Multipart => {
                let content_type =
                    boundary::content_type(&self.encoding, boundary).map_err(Error::Boundary)?;
                headers.put("Content-Type", &content_type);
                for part in form_data(&self.fields, preferred) {
                    let FormPart::Variable { key, value } = part else {
                        return Err(Error::FileUnsupported);
                    };
                    body.extend(variable::write(boundary, &key, value.as_deref()));
                }
                body.extend(boundary::closing(boundary));
                target
            }
        };
        if self.method == Method::Post {
            headers.put("Content-Length", &body.len().to_string());
        }
        Ok(Plan {
            method: self.method,
            url: action::request_url(&url).map_err(Error::Url)?,
            headers,
            body,
        })
    }
}
