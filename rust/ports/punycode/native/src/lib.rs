#![forbid(unsafe_code)]

use unicode_general_category::{GeneralCategory as Category, get_general_category};
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, PartialEq, Eq)]
pub struct Overflow;

pub fn to_ascii(domain: &str) -> Result<String, Overflow> {
    let separators = ['.', '。', '．', '｡'];
    let mut result = String::with_capacity(domain.len());
    if domain.starts_with(separators) {
        result.push('.');
    }
    for label in domain.split(separators).filter(|s| !s.is_empty()) {
        if !result.is_empty() {
            result.push('.');
        }
        if label.is_ascii() {
            let start = result.len();
            result.push_str(label);
            result[start..].make_ascii_lowercase();
            continue;
        }
        let lower = lowercase(&label.nfc().collect::<String>());
        if lower.is_ascii() {
            result.push_str(&lower);
        } else {
            result.push_str("xn--");
            result.push_str(&idna::punycode::encode_str(&lower).ok_or(Overflow)?);
        }
    }
    Ok(result)
}

fn lowercase(label: &str) -> String {
    if !label.contains('Σ') {
        return label.to_lowercase();
    }
    let mut lower = String::with_capacity(label.len());
    for (index, ch) in label.char_indices() {
        if ch == 'Σ'
            && cased_in_word(label[..index].chars().rev(), Side::Before)
            && !cased_in_word(label[index + ch.len_utf8()..].chars(), Side::After)
        {
            lower.push('ς');
        } else {
            lower.extend(ch.to_lowercase());
        }
    }
    lower
}

#[derive(Clone, Copy)]
enum Side {
    Before,
    After,
}

fn cased_in_word(chars: impl Iterator<Item = char>, side: Side) -> bool {
    let mut mark = false;
    let mut numeric = false;
    let mut connector = false;
    for ch in chars {
        let category = get_general_category(ch);
        if category == Category::Format && ch != '\u{ad}' {
            continue;
        }
        if matches!(category, Category::NonspacingMark | Category::EnclosingMark) {
            if connector && matches!(side, Side::After) {
                break;
            }
            mark = true;
            if ch == '\u{345}' {
                return true;
            }
            continue;
        }
        if ch.is_alphanumeric() || category == Category::SpacingMark {
            if connector && numeric != ch.is_numeric() {
                break;
            }
            if ch.is_lowercase() || ch.is_uppercase() || category == Category::TitlecaseLetter {
                return true;
            }
            if matches!(ch, '々' | '一'..='龥' | '\u{f900}'..='\u{fa2d}' | 'ぁ'..='ゔ' | '゙'..='ゞ' | 'ァ'..='ヾ')
            {
                break;
            }
            mark = false;
            numeric = ch.is_numeric();
            connector = false;
        } else if !(connector || mark && matches!(side, Side::Before))
            && (matches!(ch, '\'' | '"')
                || if numeric {
                    matches!(ch, ',' | '٫')
                } else {
                    matches!(
                        category,
                        Category::DashPunctuation | Category::ConnectorPunctuation
                    ) || matches!(ch, '‧' | '\u{ad}')
                })
        {
            connector = true;
        } else {
            break;
        }
    }
    false
}
