use regex::Regex;
use std::sync::OnceLock;

fn trim(text: &str) -> &str {
    text.trim_matches(|c| c <= ' ')
}

fn nonempty(text: &str, replace: bool) -> Option<String> {
    let text = trim(text);
    if text.is_empty() {
        None
    } else if replace && text.starts_with('\\') {
        Some(format!("_{}", text.trim_start_matches('\\')))
    } else {
        Some(text.to_owned())
    }
}

fn decode(encoding: &str, value: &str) -> Option<String> {
    let encoding = encoding.to_ascii_lowercase();
    let charset: fn(&[u8]) -> std::borrow::Cow<'_, str> = match encoding.as_str() {
        "utf-8" | "utf8" => String::from_utf8_lossy,
        "latin1" | "iso-8859-1" => |bytes: &[u8]| {
            bytes
                .iter()
                .copied()
                .map(char::from)
                .collect::<String>()
                .into()
        },
        "us-ascii" | "ascii" => |bytes: &[u8]| {
            bytes
                .iter()
                .map(|&b| {
                    if b.is_ascii() {
                        char::from(b)
                    } else {
                        char::REPLACEMENT_CHARACTER
                    }
                })
                .collect::<String>()
                .into()
        },
        _ => return None,
    };
    let mut output = String::new();
    let mut input = trim(value).chars().peekable();
    while let Some(c) = input.next() {
        match c {
            '+' => output.push(' '),
            '%' => {
                let mut bytes = Vec::new();
                loop {
                    let pair = [input.next()?, input.next()?].iter().collect::<String>();
                    bytes.push(u8::try_from(i16::from_str_radix(&pair, 16).ok()?).ok()?);
                    if input.next_if_eq(&'%').is_none() {
                        break;
                    }
                }
                output.push_str(&charset(&bytes));
            }
            _ => output.push(c),
        }
    }
    nonempty(&output, true)
}

fn quoted(value: &str, single: bool) -> (&str, bool) {
    if let Some(quote @ ('"' | '\'')) = value.chars().next()
        && (quote == '"' || single)
    {
        let rest = &value[1..];
        if let Some((left, _)) = rest.split_once(&format!("{quote};")) {
            return (left, false);
        }
        if let Some(left) = rest.strip_suffix(quote) {
            return (left, true);
        }
    }
    (value.split_once(';').map_or(value, |(left, _)| left), false)
}

fn patterns() -> Option<&'static [Regex; 3]> {
    static PATTERNS: OnceLock<Option<[Regex; 3]>> = OnceLock::new();
    PATTERNS
        .get_or_init(|| {
            Some([
                Regex::new(r"(?i-u)(?:;| |^)filename\*\s*=\s*([\w-]*)'[\w-]*'").ok()?,
                Regex::new(r"(?i-u)(?:;| |^)(?:filename|file_name|name)\s*=").ok()?,
                Regex::new(r"(?i-u)(?:;| |^)filename\*\s*=").ok()?,
            ])
        })
        .as_ref()
}

#[must_use]
pub fn filename(header: Option<&str>) -> Option<String> {
    let header = header?;
    let [extended, plain, star] = patterns()?;
    if let Some(captures) = extended.captures(header) {
        let rest = &header[captures.get(0)?.end()..];
        if !rest.is_empty() {
            return decode(captures.get(1)?.as_str(), rest.split(';').next()?);
        }
    }
    let plain = plain.find(header).filter(|m| m.end() < header.len());
    let parameter = plain.or_else(|| star.find(header))?;
    let value = header[parameter.end()..].trim_start_matches(|c: char| c.is_ascii_whitespace());
    let (raw, closed) = quoted(value, plain.is_some());
    if plain.is_none() && closed {
        let inner = format!("filename*={raw}");
        if let Some(captures) = extended.captures(&inner) {
            let rest = &inner[captures.get(0)?.end()..];
            if !rest.is_empty() {
                return decode(captures.get(1)?.as_str(), rest.split(';').next()?);
            }
        }
    }
    nonempty(raw, plain.is_some())
}
