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
    InvalidPart,
    Destination(crate::destination::Error),
    Headers(crate::wireheaders::Error),
    Delimiter(crate::delimiter::Error),
    Collision(crate::collision::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Destination(error) => error.fmt(f),
            Self::Headers(error) => error.fmt(f),
            Self::Delimiter(error) => error.fmt(f),
            Self::Context(error) => error.fmt(f),
            Self::Url(error) => error.fmt(f),
            Self::Boundary(error) => error.fmt(f),
            Self::Collision(error) => error.fmt(f),
            Self::InvalidPart => f.write_str("invalid multipart metadata or file selection"),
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
        self.build(current, preferred, boundary, None)
    }

    pub fn multipart(
        &self,
        current: Option<&str>,
        preferred: Option<usize>,
        boundary: &str,
        files: &[Attachment<'_>],
    ) -> Result<Plan, Error> {
        if self.method != Method::Post || !self.encoding.eq_ignore_ascii_case("multipart/form-data")
        {
            return Err(Error::InvalidPart);
        }
        crate::collision::validate(boundary, &[]).map_err(Error::Collision)?;
        self.build(current, preferred, boundary, Some(files))
    }

    fn build(
        &self,
        current: Option<&str>,
        preferred: Option<usize>,
        boundary: &str,
        files: Option<&[Attachment<'_>]>,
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
                let mut attachments = files.unwrap_or_default().iter();
                for part in form_data(&self.fields, preferred) {
                    let bytes = match part {
                        FormPart::Variable { key, value } => {
                            if files.is_some() {
                                validate_name(&key)?;
                            }
                            variable::write(boundary, &key, value.as_deref())
                        }
                        FormPart::File(file) => {
                            let attachment = attachments.next().ok_or(Error::FileUnsupported)?;
                            if file.key != attachment.key || file.filename != attachment.filename {
                                return Err(Error::InvalidPart);
                            }
                            validate_name(&file.key)?;
                            validate_name(&file.filename)?;
                            crate::filebytes::write(
                                boundary,
                                &file.key,
                                &file.filename,
                                "application/octet-stream",
                                attachment.data,
                            )
                        }
                    };
                    if files.is_some() {
                        crate::collision::validate(boundary, &[&bytes[boundary.len()..]])
                            .map_err(Error::Collision)?;
                    }
                    body.extend(bytes);
                }
                if attachments.next().is_some() {
                    return Err(Error::InvalidPart);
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

pub struct Attachment<'a> {
    pub key: &'a str,
    pub filename: &'a str,
    pub data: &'a [u8],
}

fn validate_name(name: &str) -> Result<(), Error> {
    if name
        .chars()
        .any(|c| c.is_control() || matches!(c, '"' | '\\'))
    {
        return Err(Error::InvalidPart);
    }
    Ok(())
}

#[derive(Debug)]
pub struct CheckedPlan {
    pub method: Method,
    pub url: url::Url,
    pub headers: http::HeaderMap,
    pub body: Vec<u8>,
}

impl ParsedForm {
    pub fn checked_plan(
        &self,
        current: Option<&str>,
        preferred: Option<usize>,
        files: &[Attachment<'_>],
    ) -> Result<CheckedPlan, Error> {
        let plan = if routing::route(self.method, Some(&self.encoding)) == Route::Multipart {
            let boundary = crate::delimiter::generate().map_err(Error::Delimiter)?;
            self.multipart(current, preferred, &boundary, files)?
        } else {
            if !files.is_empty() {
                return Err(Error::InvalidPart);
            }
            self.plan(current, preferred, "")?
        };
        let url = crate::destination::validate(&plan.url).map_err(Error::Destination)?;
        let headers =
            crate::wireheaders::validate(&plan.headers, plan.body.len()).map_err(Error::Headers)?;
        Ok(CheckedPlan {
            method: plan.method,
            url,
            headers,
            body: plan.body,
        })
    }
}
