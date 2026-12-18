use crate::metadata::{CHECKED, DISABLED, ElementType, ParsedField, TYPE_VALUE};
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
        self.parse_detailed_field(html).field
    }

    #[must_use]
    pub fn parse_detailed_field(&self, html: &str) -> ParsedField {
        self.field(html, 0, &HashMap::new())
    }

    #[must_use]
    pub fn parse_fields(&self, html: &str) -> Form {
        let fields = self
            .parse_detailed_fields(html)
            .into_iter()
            .map(|parsed| parsed.field)
            .collect();
        Form { fields }
    }

    #[must_use]
    pub fn parse_detailed_fields(&self, html: &str) -> Vec<ParsedField> {
        let html = self.comments.replace_all(html, "");
        let html = self.scripts.replace_all(&html, "");
        let (masked, values) = mask_values(&html);
        self.controls
            .find_iter(&masked)
            .chain(self.selects.find_iter(&masked))
            .map(|tag| self.field(tag.as_str(), tag.start(), &values))
            .collect()
    }

    fn field(&self, tag: &str, offset: usize, values: &HashMap<usize, &str>) -> ParsedField {
        let element = self.element.captures(tag).and_then(|m| m.get(1));
        let select = element.is_some_and(|m| m.as_str().eq_ignore_ascii_case("select"));
        let unchecked = self.toggle.is_match(tag) && !self.checked.is_match(tag);
        let mut kind: Option<&str> = None;
        let mut key = None;
        let mut value: Option<String> = None;
        let mut parsed = ParsedField {
            field: InputField {
                key: None,
                value: None,
                disabled: false,
            },
            element_type: ElementType::Select,
            properties: Vec::new(),
        };
        let mut options = 0;
        for attr in self
            .quoted
            .captures_iter(tag)
            .chain(self.bare.captures_iter(tag))
        {
            let (Some(name), Some(raw)) = (attr.get(1), attr.get(2)) else {
                continue;
            };
            let raw = values
                .get(&(offset + raw.start()))
                .copied()
                .unwrap_or(raw.as_str());
            let name = name.as_str();
            if name.eq_ignore_ascii_case("type") && kind.is_none() {
                kind = Some(raw);
            } else if name.eq_ignore_ascii_case("name") && key.is_none() {
                key = Some(encode(raw));
            } else if name.eq_ignore_ascii_case("value") && value.is_none() {
                let encoded = encode(raw);
                parsed.put_property(TYPE_VALUE.to_owned(), encoded.clone());
                if unchecked {
                    parsed.put_property(CHECKED.to_owned(), "false".to_owned());
                } else {
                    value = Some(encoded);
                }
            } else if name.eq_ignore_ascii_case("value") && select {
                if let (0, Some(first)) = (options, &value) {
                    parsed.put_property("<SELECT:VALUE:0>".to_owned(), first.clone());
                    options += 1;
                }
                parsed.put_property(format!("<SELECT:VALUE:{options}>"), encode(raw));
                options += 1;
            } else {
                parsed.put_property(encode(name), encode(raw));
            }
        }
        let disabled = self.disabled.is_match(tag);
        if disabled {
            parsed.put_property(DISABLED.to_owned(), "true".to_owned());
        }
        parsed.element_type = ElementType::parse(element.map(|m| m.as_str()), kind);
        let file = parsed.element_type.is_file();
        if parsed.element_type.is_submit() && value.is_none() {
            value = Some(String::new());
        }
        if file && parsed.properties.is_empty() {
            parsed.put_property(DISABLED.to_owned(), "true".to_owned());
        }
        parsed.field = InputField {
            key,
            value,
            disabled: file || disabled,
        };
        parsed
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
