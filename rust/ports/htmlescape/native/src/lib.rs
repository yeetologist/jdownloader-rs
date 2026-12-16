#![forbid(unsafe_code)]

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Context {
    Title,
    Attribute,
    Text,
}

#[must_use]
pub fn escape(input: Option<&str>, context: Context) -> String {
    let input = input.unwrap_or_default();
    let mut output = String::with_capacity(input.len());
    let mut in_break = false;
    for c in input.chars() {
        match c {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            '\'' => output.push_str("&#39;"),
            '\r' | '\n' => {
                match context {
                    Context::Text => output.push_str("<br>"),
                    Context::Title if in_break => (),
                    Context::Title | Context::Attribute => output.push(' '),
                }
                in_break = true;
                continue;
            }
            _ => output.push(c),
        }
        in_break = false;
    }
    output
}

mod entities;
use entities::NAMED;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidCodePoint(pub i32);

impl fmt::Display for InvalidCodePoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Not a valid Unicode code point: 0x{:X}", self.0)
    }
}

impl std::error::Error for InvalidCodePoint {}

fn normalize_digit(c: char) -> char {
    const ZEROS: [u32; 36] = [
        0x0660, 0x06f0, 0x07c0, 0x0966, 0x09e6, 0x0a66, 0x0ae6, 0x0b66, 0x0be6, 0x0c66, 0x0ce6,
        0x0d66, 0x0de6, 0x0e50, 0x0ed0, 0x0f20, 0x1040, 0x1090, 0x17e0, 0x1810, 0x1946, 0x19d0,
        0x1a80, 0x1a90, 0x1b50, 0x1bb0, 0x1c40, 0x1c50, 0xa620, 0xa8d0, 0xa900, 0xa9d0, 0xa9f0,
        0xaa50, 0xabf0, 0xff10,
    ];
    if c.is_ascii() {
        return c;
    }
    if matches!(c, 'Ａ'..='Ｆ' | 'ａ'..='ｆ') {
        return char::from_u32(u32::from(c) - 0xfee0).unwrap_or(c);
    }
    ZEROS
        .iter()
        .find_map(|zero| char::from_digit(u32::from(c).wrapping_sub(*zero), 10))
        .unwrap_or(c)
}

fn parse_entity(entity: &str) -> Option<i32> {
    let Some(number) = entity.strip_prefix('#') else {
        let index = NAMED
            .binary_search_by_key(&entity, |&(name, _)| name)
            .ok()?;
        return Some(i32::from(NAMED[index].1));
    };
    let (digits, radix) = match number.strip_prefix(['x', 'X']) {
        Some(hex) => (hex, 16),
        None => (number, 10),
    };
    if digits.is_ascii() {
        return i32::from_str_radix(digits, radix).ok();
    }
    let normalized: String = digits.chars().map(normalize_digit).collect();
    i32::from_str_radix(&normalized, radix).ok()
}

fn append_entity(output: &mut Vec<u16>, point: i32) -> Result<(), InvalidCodePoint> {
    if point > 0 {
        if let Ok(unit) = u16::try_from(point) {
            output.push(unit);
        } else {
            let c = u32::try_from(point)
                .ok()
                .and_then(char::from_u32)
                .ok_or(InvalidCodePoint(point))?;
            output.extend_from_slice(c.encode_utf16(&mut [0; 2]));
        }
    }
    Ok(())
}

#[doc = include_str!("../unescape.md")]
pub fn unescape(input: Option<&str>, trim: bool) -> Result<Option<Vec<u16>>, InvalidCodePoint> {
    let Some(input) = input else { return Ok(None) };
    let mut output = Vec::with_capacity(input.len());
    for part in input.split_inclusive(';') {
        let body = part.strip_suffix(';').unwrap_or(part);
        if let Some((prefix, entity)) = body.rsplit_once('&')
            && let Some(point) = parse_entity(entity)
        {
            output.extend(prefix.encode_utf16());
            append_entity(&mut output, point)?;
        } else {
            output.extend(part.encode_utf16());
        }
    }
    if trim {
        let start = output.iter().take_while(|&&unit| unit <= 32).count();
        output.drain(..start);
        while output.last().is_some_and(|&unit| unit <= 32) {
            output.pop();
        }
    }
    Ok(Some(output))
}
