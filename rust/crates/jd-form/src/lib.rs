pub mod action;
pub mod binary;
pub mod bodymode;
pub mod boundary;
pub mod brotlidecode;
pub mod brreader;
pub mod cancel;
mod case;
pub mod chain;
pub mod chunked;
pub mod chunkreader;
pub mod collision;
pub mod context;
pub mod cookiecache;
pub mod deflate;
pub mod deflatereader;
pub mod delimiter;
pub mod destination;
pub mod disposition;
mod document;
pub mod entities;
pub mod expiry;
pub mod extract;
pub mod fallback;
pub mod filebytes;
pub mod fixedbody;
pub mod fixedreader;
pub mod forward;
pub mod getquery;
pub mod gzip;
pub mod gzipreader;
pub mod header;
pub mod headers;
pub mod image;
pub mod incremental;
pub mod inherit;
pub mod jar;
pub mod length;
pub mod limits;
pub mod mediatype;
mod metadata;
pub mod method;
mod parser;
mod parts;
pub mod payload;
pub mod plan;
pub mod postedit;
pub mod postmode;
pub mod postvars;
pub mod redirect;
pub mod replaybody;
pub mod response;
pub mod responseheaders;
pub mod reuse;
pub mod routing;
pub mod scope;
pub mod sequence;
pub mod setcookie;
pub mod status;
pub mod streamhead;
pub mod streaming;
pub mod submit;
pub mod trailers;
pub mod transfer;
pub mod upload;
pub mod variable;
pub mod wireheaders;

pub use document::{DocumentParser, ParsedForm};
pub use metadata::{CHECKED, DISABLED, Element, ElementType, ParsedField, TYPE_VALUE};
pub use parser::FieldParser;
pub use parts::{FormPart, form_data};

use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputField {
    pub key: Option<String>,
    pub value: Option<String>,
    pub disabled: bool,
}

#[derive(Default, Debug)]
pub struct Form {
    fields: Vec<InputField>,
}

impl Form {
    #[must_use]
    pub fn fields(&self) -> &[InputField] {
        &self.fields
    }

    pub fn insert(&mut self, field: InputField, index: i32) {
        let index = usize::try_from(index)
            .unwrap_or(self.fields.len())
            .min(self.fields.len());
        self.fields.insert(index, field);
    }

    pub fn best_variable(&self, query: Option<&str>) -> Result<Option<&str>, jd_distance::Error> {
        let mut best = None;
        let mut minimum = i32::MAX;
        for field in &self.fields {
            let key = field.key.as_deref();
            let edits = jd_distance::distance(query, key)?;
            if edits == 0 {
                return Ok(key);
            }
            if edits < minimum {
                best = key;
                minimum = edits;
            }
        }
        Ok(best)
    }

    #[must_use]
    pub fn index_by_name(&self, name: &str) -> Option<usize> {
        self.fields.iter().position(|field| {
            field
                .key
                .as_deref()
                .unwrap_or_default()
                .eq_ignore_ascii_case(name)
        })
    }

    pub fn put(&mut self, name: &str, value: Option<&str>) {
        if let Some(index) = self.index_by_name(name) {
            self.fields[index].value = value.map(|text| text.trim_matches(|c| c <= ' ').to_owned());
        } else {
            self.fields.push(InputField {
                key: Some(name.to_owned()),
                value: value.map(str::to_owned),
                disabled: false,
            });
        }
    }

    fn enabled_pairs(&self) -> impl Iterator<Item = (&str, Option<&str>)> {
        self.fields
            .iter()
            .filter(|field| !field.disabled)
            .filter_map(|field| Some((field.key.as_deref()?, field.value.as_deref())))
    }

    #[must_use]
    pub fn vars_map(&self) -> HashMap<&str, Option<&str>> {
        self.enabled_pairs().collect()
    }

    #[must_use]
    pub fn property_string(&self) -> String {
        properties(&self.fields)
    }
}

fn properties<'a>(fields: impl IntoIterator<Item = &'a InputField>) -> String {
    let mut result = String::new();
    for field in fields {
        let Some(key) = field.key.as_deref().filter(|_| !field.disabled) else {
            continue;
        };
        let value = field.value.as_deref();
        if !result.is_empty() {
            result.push('&');
        }
        result.push_str(key);
        result.push('=');
        result.push_str(value.unwrap_or("null"));
    }
    result
}
