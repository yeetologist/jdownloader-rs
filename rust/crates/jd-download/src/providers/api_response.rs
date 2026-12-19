use crate::probe::Response;
use http::{HeaderMap, StatusCode, header};
use std::io::Read;
const LIMIT: u64 = 4 << 20;
pub(crate) fn read_text<E: Copy>(
    response: Response,
    invalid: E,
    request: E,
    limited: impl FnOnce(u64) -> E,
) -> Result<(StatusCode, HeaderMap, String), E> {
    if let Some(wait) = crate::retry::response_delay(&response) {
        return Err(limited(wait));
    }
    let (parts, body) = response.into_parts();
    let mut raw = Vec::new();
    body.take(LIMIT + 1)
        .read_to_end(&mut raw)
        .map_err(|_| request)?;
    if raw.len() as u64 > LIMIT {
        return Err(invalid);
    }
    let text = String::from_utf8(raw).map_err(|_| invalid)?;
    Ok((parts.status, parts.headers, text))
}

pub(crate) fn retry_after(headers: &HeaderMap, default_secs: u64) -> u64 {
    crate::retry::retry_seconds(headers).unwrap_or(default_secs)
}

pub(crate) fn looks_like_html_or_text(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_ascii_lowercase)
        .is_some_and(|ct| {
            ct.contains("text/html") || ct.contains("text/plain") || ct.contains("application/json")
        })
}
