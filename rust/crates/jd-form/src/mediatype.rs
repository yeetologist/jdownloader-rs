use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexOutOfBounds;

impl fmt::Display for IndexOutOfBounds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("charset offset exceeds content type length")
    }
}

impl std::error::Error for IndexOutOfBounds {}

#[must_use]
pub fn content_type(header: Option<&str>) -> &str {
    header.unwrap_or("unknown")
}

#[must_use]
pub fn charset(header: Option<&str>, custom: Option<&str>) -> Option<String> {
    try_charset(header, custom).ok().flatten()
}

pub fn try_charset(
    header: Option<&str>,
    custom: Option<&str>,
) -> Result<Option<String>, IndexOutOfBounds> {
    if let Some(custom) = custom {
        return Ok(Some(custom.to_owned()));
    }
    let content = content_type(header);
    let lower = content.to_lowercase();
    let Some(found) = lower.find("charset=") else {
        return Ok(None);
    };
    let index = lower[..found].encode_utf16().count();
    if index == 0 {
        return Ok(None);
    }
    let units: Vec<u16> = content.encode_utf16().collect();
    let rest = units.get(index + 8..).ok_or(IndexOutOfBounds)?;
    let text = String::from_utf16_lossy(rest);
    let mut value = text.trim_matches(|c| c <= ' ');
    if value.encode_utf16().count() <= 2 {
        return Ok(None);
    }
    if let Some(stripped) = value.strip_prefix('"') {
        value = stripped;
        if let Some(last) = value.rfind('"').filter(|&last| last > 0) {
            value = &value[..last];
        }
    }
    Ok(Some(value.to_owned()))
}
