use std::fmt;

const MAX_NAME_BYTES: usize = 255;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    Empty,
    TooLong,
    ForbiddenCharacter(char),
    AmbiguousEdge,
    Reserved,
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("empty destination name"),
            Self::TooLong => write!(f, "destination name exceeds {MAX_NAME_BYTES} bytes"),
            Self::ForbiddenCharacter(c) => write!(f, "forbidden filename character {c:?}"),
            Self::AmbiguousEdge => f.write_str("outer space or trailing dot in destination name"),
            Self::Reserved => f.write_str("reserved device name"),
        }
    }
}

impl std::error::Error for NameError {}

pub fn validate_name(name: &str) -> Result<(), NameError> {
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    if name.len() > MAX_NAME_BYTES {
        return Err(NameError::TooLong);
    }
    if name.starts_with(' ') || name.ends_with([' ', '.']) {
        return Err(NameError::AmbiguousEdge);
    }
    for c in name.chars() {
        if c.is_control()
            || "<>:\"/\\|?*".contains(c)
            || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        {
            return Err(NameError::ForbiddenCharacter(c));
        }
    }
    let base = name.split_once('.').map_or(name, |(base, _)| base);
    let device = base.trim_end_matches(' ').to_ascii_uppercase();
    if matches!(
        device.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) || device
        .strip_prefix("COM")
        .or_else(|| device.strip_prefix("LPT"))
        .is_some_and(|port| port.chars().count() == 1 && "0123456789¹²³".contains(port))
    {
        return Err(NameError::Reserved);
    }
    Ok(())
}
