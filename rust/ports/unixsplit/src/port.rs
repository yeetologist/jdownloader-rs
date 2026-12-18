#![forbid(unsafe_code)]

use jd_unixsplit::{Error, parse, suffix};

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Segment {
    Text(String),
    Units {
        #[serde(rename = "$utf16")]
        units: Vec<u16>,
    },
}

pub fn parse_segment(segment: Option<serde_json::Value>) -> Result<i32, String> {
    let segment = segment
        .map(serde_json::from_value::<Segment>)
        .transpose()
        .map_err(|e| e.to_string())?;
    match segment {
        Some(Segment::Text(text)) => Ok(parse(text.encode_utf16())),
        Some(Segment::Units { units }) => Ok(parse(units)),
        None => Err("NullPointerException: Cannot invoke \"String.length()\" because \"<parameter1>\" is null".into()),
    }
}

pub fn build_segment(value: i32, suffix_length: i32) -> Result<serde_json::Value, String> {
    let units = suffix(value, suffix_length).map_err(|error| match error {
        Error::TooLarge { maximum } => format!("IllegalArgumentException: value:{value} is too large for suffixLength:{suffix_length}(max:{maximum})"),
        Error::NegativeWidth => format!("NegativeArraySizeException: {suffix_length}"),
        Error::ArrayLimit => "OutOfMemoryError: Requested array size exceeds VM limit".into(),
        Error::Allocation => "OutOfMemoryError: Java heap space".into(),
    })?;
    Ok(match String::from_utf16(&units) {
        Ok(text) => text.into(),
        Err(_) => serde_json::json!({"$utf16": units}),
    })
}
