use jd_form::entities;
use percent_encoding::percent_decode_str;
pub(crate) struct Pattern(Option<regex::Regex>);
impl Pattern {
    pub(crate) fn new(pattern: &str) -> Self {
        Self(regex::Regex::new(pattern).ok())
    }
    pub(crate) fn is_match(&self, text: &str) -> bool {
        self.0.as_ref().is_some_and(|re| re.is_match(text))
    }
    pub(crate) fn find_iter<'a>(&'a self, text: &'a str) -> impl Iterator<Item = regex::Match<'a>> {
        self.0.iter().flat_map(move |re| re.find_iter(text))
    }
    pub(crate) fn find<'a>(&self, text: &'a str) -> Option<regex::Match<'a>> {
        self.0.as_ref()?.find(text)
    }
    pub(crate) fn captures<'a>(&self, text: &'a str) -> Option<regex::Captures<'a>> {
        self.0.as_ref()?.captures(text)
    }
    pub(crate) fn captures_iter<'a>(
        &'a self,
        text: &'a str,
    ) -> impl Iterator<Item = regex::Captures<'a>> {
        self.0.iter().flat_map(move |re| re.captures_iter(text))
    }
    pub(crate) fn replace_all<'a>(
        &self,
        text: &'a str,
        replacement: &str,
    ) -> std::borrow::Cow<'a, str> {
        self.0
            .as_ref()
            .map_or_else(|| text.into(), |re| re.replace_all(text, replacement))
    }
}

macro_rules! rx {
    ($pattern:expr) => {{
        static RE: std::sync::OnceLock<$crate::hostweb::text::Pattern> = std::sync::OnceLock::new();
        RE.get_or_init(|| $crate::hostweb::text::Pattern::new(concat!("(?is)", $pattern)))
    }};
}

pub(crate) use rx;

pub(crate) fn first<'a>(re: &Pattern, text: &'a str) -> Option<&'a str> {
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
    let base = whole.parse::<u64>().ok()?.checked_mul(unit)?;
    let Some(fraction) = frac else {
        return Some(base);
    };
    let digits = fraction.get(..fraction.len().min(18))?;
    let scale = 10_u128.checked_pow(digits.len().try_into().ok()?)?;
    let part = (digits.parse::<u128>().ok()?.checked_mul(unit.into())? + scale / 2) / scale;
    base.checked_add(part.try_into().ok()?)
}
