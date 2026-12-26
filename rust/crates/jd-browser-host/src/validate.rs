use crate::protocol::{
    MAX_DESCRIPTION_LENGTH, MAX_FILENAME_LENGTH, MAX_ID_LENGTH, MAX_PACKAGE_LENGTH, MAX_URL_LENGTH,
};
use std::path::Path;
use url::Url;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ValidationError {
    #[error("request id must be 1..={MAX_ID_LENGTH} printable ASCII characters")]
    RequestId,
    #[error("URL must be an HTTP or HTTPS URL without credentials or control characters")]
    Url,
    #[error("URL length exceeds {MAX_URL_LENGTH} bytes")]
    UrlLength,
    #[error("package name must be a safe single segment of 1..={MAX_PACKAGE_LENGTH} characters")]
    PackageName,
    #[error("filename must be a safe portable name of 1..={MAX_FILENAME_LENGTH} characters")]
    Filename,
    #[error("description length exceeds {MAX_DESCRIPTION_LENGTH} bytes")]
    Description,
    #[error("selection must be 'all' or a comma/hyphen list of positive integers")]
    Selection,
    #[error("CLI binary path must point to an existing regular file")]
    CliBinary,
    #[error("attention id must be 'job:<id>' or 'link:<id>' with a positive integer")]
    AttentionId,
    #[error("job_id does not match the bound attention_id")]
    CrossJobBinding,
}

pub fn request_id(raw: &str) -> Result<(), ValidationError> {
    if raw.is_empty()
        || raw.len() > MAX_ID_LENGTH
        || !raw
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && !byte.is_ascii_control())
    {
        return Err(ValidationError::RequestId);
    }
    Ok(())
}

pub fn http_url(raw: &str) -> Result<Url, ValidationError> {
    if raw.is_empty() || raw.len() > MAX_URL_LENGTH {
        return Err(ValidationError::UrlLength);
    }
    if raw
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace() || ch == '\0')
    {
        return Err(ValidationError::Url);
    }
    let parsed = Url::parse(raw).map_err(|_| ValidationError::Url)?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err(ValidationError::Url);
    }
    Ok(parsed)
}

pub fn cleanup_package_name(raw: &str) -> Result<String, ValidationError> {
    let trimmed = strip_trailing_domain_suffix(raw.trim()).trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_PACKAGE_LENGTH
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains("..")
        || trimmed.chars().any(|ch| {
            ch.is_control()
                || matches!(
                    ch,
                    '/' | '\\' | '\0' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
                )
        })
    {
        return Err(ValidationError::PackageName);
    }
    Ok(trimmed.to_owned())
}

fn strip_trailing_domain_suffix(input: &str) -> &str {
    let Some((prefix, suffix)) = input.rsplit_once(" - ") else {
        return input;
    };
    let domain = suffix.trim();
    let Some((label, tld)) = domain.rsplit_once('.') else {
        return input;
    };
    let valid_label = !label.is_empty()
        && label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    let valid_tld = (2..=3).contains(&tld.len()) && tld.bytes().all(|b| b.is_ascii_lowercase());
    if valid_label && valid_tld && !prefix.trim().is_empty() {
        prefix
    } else {
        input
    }
}

pub fn filename(raw: &str) -> Result<String, ValidationError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_FILENAME_LENGTH
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains("..")
        || trimmed.chars().any(|ch| {
            ch.is_control()
                || matches!(
                    ch,
                    '/' | '\\' | '\0' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
                )
        })
    {
        return Err(ValidationError::Filename);
    }
    Ok(trimmed.to_owned())
}

pub fn description(raw: &str) -> Result<(), ValidationError> {
    if raw.len() > MAX_DESCRIPTION_LENGTH || raw.chars().any(|ch| ch.is_control() && ch != ' ') {
        return Err(ValidationError::Description);
    }
    Ok(())
}

pub fn selection(raw: &str) -> Result<String, ValidationError> {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("all") {
        return Ok("all".to_owned());
    }
    if trimmed.is_empty() || trimmed.len() > 256 {
        return Err(ValidationError::Selection);
    }
    for part in trimmed.split(',') {
        if part.is_empty() {
            return Err(ValidationError::Selection);
        }
        if let Some((start, end)) = part.split_once('-') {
            let a = parse_positive_u64(start)?;
            let b = parse_positive_u64(end)?;
            if a > b {
                return Err(ValidationError::Selection);
            }
        } else {
            let _ = parse_positive_u64(part)?;
        }
    }
    Ok(trimmed.to_owned())
}

fn parse_positive_u64(part: &str) -> Result<u64, ValidationError> {
    if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ValidationError::Selection);
    }
    let value = part
        .parse::<u64>()
        .map_err(|_| ValidationError::Selection)?;
    if value == 0 {
        return Err(ValidationError::Selection);
    }
    Ok(value)
}

pub fn cli_binary(path: &Path) -> Result<(), ValidationError> {
    let meta = path.metadata().map_err(|_| ValidationError::CliBinary)?;
    if !meta.is_file() {
        return Err(ValidationError::CliBinary);
    }
    Ok(())
}

pub fn attention_binding(
    attention_id: &str,
    job_id: Option<u64>,
) -> Result<Option<u64>, ValidationError> {
    if let Some(rest) = attention_id.strip_prefix("job:") {
        let parsed = rest
            .parse::<u64>()
            .ok()
            .filter(|&v| v > 0)
            .ok_or(ValidationError::AttentionId)?;
        if let Some(provided) = job_id
            && provided != parsed
        {
            return Err(ValidationError::CrossJobBinding);
        }
        return Ok(Some(parsed));
    }
    if let Some(rest) = attention_id.strip_prefix("link:") {
        let _ = rest
            .parse::<u64>()
            .ok()
            .filter(|&v| v > 0)
            .ok_or(ValidationError::AttentionId)?;
        if job_id.is_some() {
            return Err(ValidationError::CrossJobBinding);
        }
        return Ok(None);
    }
    Err(ValidationError::AttentionId)
}
