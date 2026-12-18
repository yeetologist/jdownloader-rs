use crate::{
    FieldParser, ParsedField, entities,
    extract::Extractor,
    header::HeaderParser,
    method::{self, Method},
};
use std::collections::HashMap;

pub struct DocumentParser {
    extractor: Extractor,
    header: HeaderParser,
    fields: FieldParser,
}

pub struct ParsedForm {
    pub html: String,
    pub action: Option<String>,
    pub method: Method,
    pub encoding: String,
    pub properties: HashMap<String, String>,
    pub fields: Vec<ParsedField>,
}

impl ParsedForm {
    pub fn resolved_action(
        &self,
        base: Option<&str>,
    ) -> Result<Option<String>, crate::action::Error> {
        crate::action::resolve(base, self.action.as_deref())
    }
}

impl DocumentParser {
    pub fn new() -> Result<Self, regex::Error> {
        Ok(Self {
            extractor: Extractor::new()?,
            header: HeaderParser::new()?,
            fields: FieldParser::new()?,
        })
    }

    pub fn forms(&self, html: &str) -> Result<Vec<ParsedForm>, entities::Error> {
        self.extractor
            .forms(html)
            .into_iter()
            .map(|source| self.parse(source))
            .collect()
    }

    pub fn parse(&self, html: String) -> Result<ParsedForm, entities::Error> {
        let entries = self.header.entries(&html);
        let (method, encoding) = method::settings(&entries);
        let mut action = None;
        let mut properties = HashMap::new();
        for (name, value) in entries {
            if name.eq_ignore_ascii_case("action") {
                action = Some(entities::try_decode(&value)?);
            } else if !name.eq_ignore_ascii_case("method") && !name.eq_ignore_ascii_case("enctype")
            {
                properties.insert(name, value);
            }
        }
        let fields = self.fields.parse_detailed_fields(&html);
        Ok(ParsedForm {
            html,
            action,
            method,
            encoding,
            properties,
            fields,
        })
    }
}
