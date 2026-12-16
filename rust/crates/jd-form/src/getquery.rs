use crate::action::{Error, locate};

pub fn merge(action: &str, properties: &str) -> Result<String, Error> {
    if properties
        .chars()
        .all(|c| matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r'))
    {
        return Ok(action.to_owned());
    }
    locate(action, &format!("&{properties}"))
}
