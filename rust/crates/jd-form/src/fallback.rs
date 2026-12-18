use crate::action;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    MalformedCurrent,
    NoRequest,
    InvalidLocation,
    MalformedUrl,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::MalformedCurrent => "malformed current request URL",
            Self::NoRequest => "no request available for relative location",
            Self::InvalidLocation => "unsupported or invalid location",
            Self::MalformedUrl => "malformed resolved URL",
        })
    }
}

impl std::error::Error for Error {}

fn absolute(location: &str) -> bool {
    ["http://", "https://", "ftp://"].iter().any(|prefix| {
        location.strip_prefix(prefix).is_some_and(|rest| {
            !rest.is_empty()
                && !rest
                    .chars()
                    .any(|c| matches!(c, '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}'))
        })
    })
}

pub fn resolve(current: Option<&str>, location: &str) -> Result<String, Error> {
    if current.is_some_and(|text| !action::valid_base(text)) {
        return Err(Error::MalformedCurrent);
    }
    if absolute(location)
        && let Ok(url) = action::request_url(&location.replace(' ', "%20"))
    {
        return Ok(url);
    }
    let current = current.ok_or(Error::NoRequest)?;
    match action::relative(current, location) {
        Ok(Some(url)) => Ok(url),
        Ok(None) => Err(Error::MalformedUrl),
        Err(action::Error::MalformedBase) => Err(Error::MalformedCurrent),
        Err(action::Error::InvalidLocation) => Err(Error::InvalidLocation),
    }
}
