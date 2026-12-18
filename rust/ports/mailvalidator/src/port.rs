#![forbid(unsafe_code)]

pub fn is_email(mail: Option<String>) -> Result<bool, String> {
    Ok(jd_mailvalidator::is_email(mail.as_deref()))
}
