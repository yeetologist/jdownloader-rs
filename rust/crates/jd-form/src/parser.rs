use crate::{Form, InputField};
use regex::Regex;
use std::collections::HashMap;

pub struct FieldParser {
    comments: Regex,
    scripts: Regex,
    controls: Regex,
    selects: Regex,
    element: Regex,
    disabled: Regex,
    checked: Regex,
    toggle: Regex,
    quoted: Regex,
    bare: Regex,
}

impl FieldParser {
    pub fn new() -> Result<Self, regex::Error> {
        Ok(Self {
            comments: Regex::new(r"(?s)<!--.*?-->")?,
            scripts: Regex::new(r"(?s)<script[^>]*>.*?</script>")?,
            controls: Regex::new(r"(?is)<[\t-\r ]*(?:input|textarea|button).*?>")?,
            selects: Regex::new(r"(?is)<[\t-\r ]*select.*?</select>")?,
            element: Regex::new(r"(?i)<[\t-\r ]*(button|input|select|textarea)")?,
            disabled: Regex::new(r"(?i)[\t-\r ]disabled")?,
            checked: Regex::new(r"(?i)[\t-\r ]checked")?,
            toggle: Regex::new(r#"(?i)type[\t-\r ]?=[\t-\r ]?"?(?:checkbox|radio)""#)?,
            quoted: Regex::new(r#"(?s)([a-zA-Z0-9_]+)[\t-\r ]*=[\t-\r ]*"(.*?)""#)?,
            bare: Regex::new(r#"[\t-\r ]+([a-zA-Z0-9_]+)[\t-\r ]*=[\t-\r ]*([^\t-\r "'>]+)"#)?,
        })
    }

    #[must_use]
    pub fn parse_field(&self, html: &str) -> InputField {
        self.field(html, 0, &HashMap::new())
    }

    #[must_use]
    pub fn parse_fields(&self, html: &str) -> Form {
        let html = self.comments.replace_all(html, "");
        let html = self.scripts.replace_all(&html, "");
        let (masked, values) = mask_values(&html);
        let fields = self
            .controls
            .find_iter(&masked)
            .chain(self.selects.find_iter(&masked))
            .map(|tag| self.field(tag.as_str(), tag.start(), &values))
            .collect();
        Form { fields }
    }

    fn field(&self, tag: &str, offset: usize, values: &HashMap<usize, &str>) -> InputField {
        let element = self
            .element
            .captures(tag)
            .map(|m| m[1].to_ascii_lowercase());
        let mut kind = None;
        let mut key = None;
        let mut value = None;
        let unchecked = self.toggle.is_match(tag) && !self.checked.is_match(tag);
        for attr in self
            .quoted
            .captures_iter(tag)
            .chain(self.bare.captures_iter(tag))
        {
            let Some(raw) = attr.get(2) else { continue };
            let raw = values
                .get(&(offset + raw.start()))
                .copied()
                .unwrap_or(raw.as_str());
            match attr[1].to_ascii_lowercase().as_str() {
                "name" if key.is_none() => key = Some(encode(raw)),
                "value" if value.is_none() && !unchecked => value = Some(encode(raw)),
                "type" if kind.is_none() => kind = Some(raw.to_ascii_lowercase()),
                _ => (),
            }
        }
        let submit = match element.as_deref() {
            Some("button") => !matches!(kind.as_deref(), Some("button" | "reset")),
            Some("input") => kind.as_deref() == Some("submit"),
            _ => false,
        };
        if submit && value.is_none() {
            value = Some(String::new());
        }
        let file = element.as_deref() == Some("input") && kind.as_deref() == Some("file");
        InputField {
            key,
            value,
            disabled: file || self.disabled.is_match(tag),
        }
    }
}

fn encode(value: &str) -> String {
    form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

fn quoted_ranges(html: &str, quote: char) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    let mut marks = html
        .match_indices(quote)
        .filter(|(index, _)| !html[..*index].ends_with('\\'));
    std::iter::from_fn(move || {
        let (start, _) = marks.next()?;
        let (end, _) = marks.next()?;
        Some(start..end + 1)
    })
}

fn mask_values(html: &str) -> (String, HashMap<usize, &str>) {
    let mut values = HashMap::new();
    let mut masked = String::with_capacity(html.len());
    let mut cursor = 0;
    for range in quoted_ranges(html, '"').chain(std::iter::once(html.len()..html.len())) {
        let gap = &html[cursor..range.start];
        let base = cursor;
        for span in quoted_ranges(gap, '\'')
            .map(|r| base + r.start..base + r.end)
            .chain(std::iter::once(range))
        {
            masked.push_str(&html[cursor..span.start]);
            cursor = span.end;
            if !span.is_empty() {
                values.insert(masked.len(), &html[span.start + 1..span.end - 1]);
                masked.push_str("X ");
            }
        }
    }
    (masked, values)
}
