#![forbid(unsafe_code)]

use jd_html_encoding::{Context, escape};

pub fn escape_title(input: Option<String>) -> Result<String, String> {
    Ok(escape(input.as_deref(), Context::Title))
}

pub fn escape_attribute(input: Option<String>) -> Result<String, String> {
    Ok(escape(input.as_deref(), Context::Attribute))
}
