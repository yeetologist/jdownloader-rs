use jd_form::entities;
use percent_encoding::percent_decode_str;
use regex::Regex;

macro_rules! rx {
    ($pattern:expr) => {{
        static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
        RE.get_or_init(|| {
            regex::Regex::new(concat!("(?is)", $pattern)).unwrap_or_else(|_| unreachable!())
        })
    }};
}

pub(crate) use rx;

pub(crate) fn first<'a>(re: &Regex, text: &'a str) -> Option<&'a str> {
    re.captures(text).and_then(|c| c.get(1)).map(|m| m.as_str())
}

pub(crate) fn decode(text: &str) -> String {
    entities::try_decode(text).unwrap_or_else(|_| text.to_owned())
}

pub(crate) fn safe_component(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c == '/' || c == '\\' || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches(['.', ' ']).to_owned();
    (!cleaned.is_empty() && cleaned != "." && cleaned != ".." && cleaned.len() <= 255)
        .then_some(cleaned)
}

pub(crate) fn url_name(segment: &str) -> Option<String> {
    let decoded = percent_decode_str(segment).decode_utf8().ok()?;
    safe_component(&decode(&decoded))
}

pub(crate) fn size(raw: &str, kibi: Option<bool>) -> Option<u64> {
    let text = decode(raw);
    let caps = rx!(r"(\d+)[.,:](\d+)").captures(&text);
    let (whole, frac) = match &caps {
        Some(c) => (c.get(1)?.as_str(), c.get(2).map(|m| m.as_str())),
        None => (first(rx!(r"(\d+)"), &text)?, None),
    };
    let kibi = kibi.unwrap_or_else(|| rx!(r"(ib|ig)").is_match(&text));
    let unit: u64 = [
        (rx!(r"t((é|e)ra(-| )?)?(b|byte|ib|ig|o|octet)"), 4),
        (rx!(r"g(iga(-| )?)?(b|byte|ib|ig|o|octet)"), 3),
        (rx!(r"m((é|e)ga(-| )?)?(b|byte|ib|o|octet)"), 2),
        (rx!(r"k(ilo(-| )?)?(b|byte|ib|o|octet)"), 1),
    ]
    .iter()
    .find(|(re, _)| re.is_match(&text))
    .map_or(1, |(_, power)| {
        if kibi { 1024u64 } else { 1000 }.pow(*power)
    });
    match frac.filter(|f| f.parse::<u64>().is_ok_and(|v| v > 0)) {
        Some(f) => {
            let value: f64 = format!("{whole}.{f}").parse().ok()?;
            #[allow(
                clippy::cast_precision_loss,
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss
            )]
            let bytes = (value * unit as f64).round() as u64;
            Some(bytes)
        }
        None => whole.parse::<u64>().ok()?.checked_mul(unit),
    }
}
