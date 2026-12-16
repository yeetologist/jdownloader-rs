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
            controls: Regex::new(r"(?is)<\s*(?:input|textarea|button).*?>")?,
            selects: Regex::new(r"(?is)<\s*select.*?</select>")?,
            element: Regex::new(r"(?i)<\s*(button|input|select|textarea)")?,
            disabled: Regex::new(r"(?i)\sdisabled")?,
            checked: Regex::new(r"(?i)\schecked")?,
            toggle: Regex::new(r#"(?i)type\s?=\s?"?(?:checkbox|radio)""#)?,
            quoted: Regex::new(r#"(?s)([a-zA-Z0-9_]+)\s*=\s*"(.*?)""#)?,
            bare: Regex::new(r#"\s+([a-zA-Z0-9_]+)\s*=\s*([^\s"'>]+)"#)?,
        })
    }

    #[must_use]
    pub fn parse_field(&self, html: &str) -> InputField {
        self.field(html, &HashMap::new())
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
            .map(|tag| self.field(tag.as_str(), &values))
            .collect();
        Form { fields }
    }

    fn field(&self, tag: &str, values: &HashMap<String, &str>) -> InputField {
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
            let raw = values.get(&attr[2]).copied().unwrap_or(&attr[2]);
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

fn mask_values(html: &str) -> (String, HashMap<String, &str>) {
    let mut masked = String::with_capacity(html.len());
    let mut values = HashMap::new();
    let mut cursor = 0;
    let mut quotes = html
        .match_indices(['\'', '"'])
        .filter(|(i, _)| !html[..*i].ends_with('\\'));
    while let Some((start, quote)) = quotes.next() {
        let Some((end, _)) = quotes.find(|(_, q)| *q == quote) else {
            break;
        };
        masked.push_str(&html[cursor..start]);
        let token = format!("\0{start}\0");
        masked.push_str(&token);
        masked.push(' ');
        values.insert(token, &html[start + 1..end]);
        cursor = end + 1;
    }
    masked.push_str(&html[cursor..]);
    (masked, values)
}
